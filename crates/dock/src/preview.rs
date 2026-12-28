use glass_core::{concentric_radius, DockConfig, Spring, ThemeConfig, R_COMPACT};
use glass_gfx::{
    clamp_popup_rect_in_work_area, color_with_alpha, dpi_from_wm_dpichanged, draw_specular_rim,
    monitor_from_point, os_backdrop_tier, DesignTokens, FontWeight, GfxSurface,
    GlassBackdropWindow, OsBackdropTier, PopupAlignX, PopupAlignY, RoundedBlurBackdrop, TextAlign,
};
use glass_win_shell::{
    activate_or_toggle_window, close_window, media_next, media_play_pause, media_prev, WindowInfo,
};
use std::cell::RefCell;
use std::path::Path;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
    D2D1_PRIMITIVE_BLEND_COPY, D2D1_PRIMITIVE_BLEND_SOURCE_OVER, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;
use windows::Win32::Graphics::Dwm::{
    DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmUnregisterThumbnail,
    DwmUpdateThumbnailProperties, DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY,
    DWM_TNP_RECTDESTINATION, DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CombineRgn, CreateRoundRectRgn, DeleteObject, EndPaint, SetWindowRgn, HBRUSH,
    PAINTSTRUCT, RGN_OR,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    VK_ESCAPE, VK_LBUTTON, VK_RBUTTON,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BeginDeferWindowPos, CreateWindowExW, DefWindowProcW, DeferWindowPos, DestroyWindow,
    EndDeferWindowPos, GetClientRect, GetCursorPos, GetForegroundWindow, GetWindowRect, IsIconic,
    IsWindow, IsWindowVisible, KillTimer, LoadCursorW, RegisterClassExW, SetCursor, SetTimer,
    SetWindowPos, ShowWindow, HMENU, HTCLIENT, HWND_TOPMOST, IDC_ARROW, SWP_NOACTIVATE,
    SWP_SHOWWINDOW, SW_HIDE, WM_CAPTURECHANGED, WM_DPICHANGED, WM_ERASEBKGND, WM_LBUTTONDOWN,
    WM_MBUTTONDOWN, WM_MBUTTONUP, WM_NCHITTEST, WM_PAINT, WM_SETCURSOR, WNDCLASSEXW,
    WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};

const TIMER_LEAVE_CHECK: usize = 77;
const TIMER_PREVIEW_WATCHDOG: usize = 78;
const PREVIEW_WATCHDOG_INTERVAL_MS: u32 = 50;

fn monotonic_ms() -> u64 {
    static EPOCH: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    EPOCH
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_millis() as u64
}

/// Pure geometry check deciding whether `cursor_px` lies inside the Live DWM Preview,
/// its currently hovered Dock icon, or the narrow vertical bridge corridor connecting them.
pub fn is_cursor_inside_dock_preview_corridor(
    cursor_px: (i32, i32),
    preview_rect_px: (i32, i32, i32, i32),
    icon_rect_px: Option<(i32, i32, i32, i32)>,
    dpi: f32,
) -> bool {
    let (cx, cy) = cursor_px;
    let (pl, pt, pr, pb) = preview_rect_px;
    if pr <= pl || pb <= pt {
        return false;
    }
    let scale = dpi.max(96.0) / 96.0;
    let pad = (4.0 * scale).round() as i32;
    let in_preview = cx >= pl - pad && cx <= pr + pad && cy >= pt - pad && cy <= pb + pad;
    if in_preview {
        return true;
    }
    if let Some((il, it, ir, ib)) = icon_rect_px {
        if ir > il && ib > it {
            let in_icon = cx >= il - pad && cx <= ir + pad && cy >= it - pad && cy <= ib + pad;
            if in_icon {
                return true;
            }
            // Narrow vertical corridor strictly between preview bottom and icon top.
            if it >= pb - pad {
                let bridge_pad = (10.0 * scale).round() as i32;
                let bl = (il - bridge_pad).max(pl - pad);
                let br = (ir + bridge_pad).min(pr + pad);
                if br >= bl && cx >= bl && cx <= br && cy >= pb - pad && cy <= it + pad {
                    return true;
                }
            }
        }
    }
    false
}

/// Deterministic hide watchdog state machine for the Live DWM Preview strip.
/// Guards against dropped `WM_MOUSELEAVE`, synthetic stationary `WM_MOUSEMOVE` resets,
/// outside clicks, `Esc`, and foreground changes.
#[derive(Debug, Clone)]
pub struct PreviewHideWatchdog {
    pub hide_delay_ms: u32,
    outside_since_ms: Option<u64>,
    last_move_px: Option<(i32, i32)>,
    opened_fg_hwnd: isize,
}

impl PreviewHideWatchdog {
    pub fn new(hide_delay_ms: u32, fg_hwnd: isize) -> Self {
        Self {
            hide_delay_ms: hide_delay_ms.clamp(60, 800),
            outside_since_ms: None,
            last_move_px: None,
            opened_fg_hwnd: fg_hwnd,
        }
    }

    pub fn reset_for_show(&mut self, hide_delay_ms: u32, fg_hwnd: isize) {
        self.hide_delay_ms = hide_delay_ms.clamp(60, 800);
        self.outside_since_ms = None;
        self.last_move_px = None;
        self.opened_fg_hwnd = fg_hwnd;
    }

    /// Returns `false` for synthetic stationary `WM_MOUSEMOVE` duplicates so they never
    /// cancel hide timers or disturb hover state.
    pub fn accept_mouse_move(&mut self, pos_px: (i32, i32)) -> bool {
        if self.last_move_px == Some(pos_px) {
            return false;
        }
        self.last_move_px = Some(pos_px);
        true
    }

    /// Advances the watchdog by one tick and returns `true` when the preview must hide immediately.
    pub fn evaluate_tick(
        &mut self,
        now_ms: u64,
        inside_corridor: bool,
        outside_click: bool,
        esc_pressed: bool,
        fg_hwnd: isize,
    ) -> bool {
        if esc_pressed {
            return true;
        }
        if outside_click && !inside_corridor {
            return true;
        }
        if self.opened_fg_hwnd != 0 && fg_hwnd != 0 && fg_hwnd != self.opened_fg_hwnd {
            return true;
        }
        if inside_corridor {
            self.outside_since_ms = None;
            return false;
        }
        let since = *self.outside_since_ms.get_or_insert(now_ms);
        now_ms.saturating_sub(since) >= self.hide_delay_ms.clamp(60, 800) as u64
    }
}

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
    badge_font: IDWriteTextFormat,
}

struct PreviewStripState {
    backdrop_hwnd: Option<HWND>,
    win11_blur: Option<RoundedBlurBackdrop>,
    win10_backdrop: Option<GlassBackdropWindow>,
    thumb_hwnd: HWND,
    overlay_hwnd: HWND,
    surface: Option<GfxSurface>,
    cached_fonts: RefCell<Option<CachedPreviewFonts>>,
    dpi: f32,
    theme: ThemeConfig,
    lang: glass_core::UiLang,
    backdrop_luma: Option<glass_core::BackdropLuma>,
    effective_blur: bool,
    media_controls_enabled: bool,
    media_playing: bool,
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
    hovered_icon_rect_px: Option<(i32, i32, i32, i32)>,
    watchdog: PreviewHideWatchdog,
    hover: HoverTarget,
    pressed: HoverTarget,
    mbutton_down_slot: Option<usize>,
    glide_x: Spring,
    gliding: bool,
    /// From `0.0` (gone) to `1.0` (shown). `fading` while it moves; on the way out `visible` is
    /// already `false`.
    presence: Spring,
    fading: bool,
    /// Where the windows are now, with the slide of the entrance included.
    placed_px: (i32, i32),
    last_motion_at: std::time::Instant,
    tracking_mouse: bool,
    watchdog_timer_armed: bool,
    leave_timer_armed: bool,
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
        let bounds = self.thumb_rects_dip.get(slot).and_then(|o| *o).unwrap_or(c);
        let pill_w = (bounds.right - bounds.left - 28.0).clamp(84.0, 118.0);
        let pill_h = 28.0;
        // Dead-center horizontally inside the visible thumbnail viewport near bottom edge (Sheet 07 Card 7D).
        let cx = (bounds.left + bounds.right) * 0.5;
        let bottom = bounds.bottom - 10.0;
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

    fn tray_radius(&self) -> f32 {
        let s = self.theme.effective_radius_scale();
        (R_COMPACT * s).clamp(8.0, 22.0)
    }

    fn card_radius(&self) -> f32 {
        // Concentric 10 DIP rounded thumbnail inside the R_COMPACT = 18 DIP neutral shell.
        concentric_radius(self.tray_radius(), self.layout.pad_x.max(8.0))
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
            self.finish_hide();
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
                self.finish_hide();
                return;
            };
            self.surface = Some(surface);
        }
        if let Some(ref mut surface) = self.surface {
            let _ = surface.resize(w_px as u32, h_px as u32, self.dpi);
        }
        // Read once per appearance, while the strip is still hidden.
        if !self.visible {
            self.backdrop_luma = glass_gfx::backdrop_luma::sample_screen(x_px, y_px, w_px, h_px);
        }
        self.visible = true;

        let tray_rad = self.tray_radius();
        let rad_px = dip_to_px(tray_rad, self.dpi);
        let card_rad_px = dip_to_px(self.card_radius(), self.dpi).max(4);
        let blur_on =
            self.effective_blur && !DesignTokens::from_theme(&self.theme).effects.high_contrast;

        // Register one live hardware DWM Thumbnail per visible card on the clean, blur-free
        // middle `thumb_hwnd` positioned 1:1 with `overlay_hwnd` (zero inset drift, zero black strip).
        let hdr_h = self.header_height();
        let slice_len = self.visible_slice().len();
        self.thumb_rects_dip.reserve(slice_len);
        let mut live_thumb_rects_px: Vec<RECT> = Vec::with_capacity(slice_len);
        for slot in 0..slice_len {
            let win = &self.windows[self.scroll_offset + slot];
            let win_hwnd = win.hwnd;
            let opacity = Self::thumb_opacity(win, self.presence.value);
            let cr = self.card_rect(slot);
            let box_l = dip_to_px(cr.left + 1.0, self.dpi);
            let box_t = dip_to_px(cr.top + hdr_h, self.dpi);
            let box_r = dip_to_px(cr.right - 1.0, self.dpi);
            let box_b = dip_to_px(cr.bottom - 1.0, self.dpi);
            unsafe {
                let src_h = HWND(win_hwnd as *mut _);
                let is_min = IsIconic(src_h).as_bool();
                if let Ok(thumb) = DwmRegisterThumbnail(self.thumb_hwnd, src_h) {
                    let dst = Self::fit_thumb_rect(thumb, src_h, box_l, box_t, box_r, box_b);
                    let props = DWM_THUMBNAIL_PROPERTIES {
                        dwFlags: DWM_TNP_RECTDESTINATION
                            | DWM_TNP_VISIBLE
                            | DWM_TNP_OPACITY
                            | DWM_TNP_SOURCECLIENTAREAONLY,
                        rcDestination: dst,
                        opacity,
                        fVisible: true.into(),
                        fSourceClientAreaOnly: (!is_min).into(),
                        ..Default::default()
                    };
                    let _ = DwmUpdateThumbnailProperties(thumb, &props);
                    self.thumbs.push(thumb);
                    live_thumb_rects_px.push(dst);
                    self.thumb_rects_dip.push(Some(D2D_RECT_F {
                        left: px_to_dip(dst.left, self.dpi),
                        top: px_to_dip(dst.top, self.dpi),
                        right: px_to_dip(dst.right, self.dpi),
                        bottom: px_to_dip(dst.bottom, self.dpi),
                    }));
                } else {
                    self.thumbs.push(0);
                    self.thumb_rects_dip.push(None);
                }
            }
        }

        // Clip `thumb_hwnd` strictly to the union of live rounded thumbnail apertures so zero
        // rectangular backing pixels or black borders leak outside the concentric 10 DIP cutouts.
        let show_thumbs = !live_thumb_rects_px.is_empty();
        if show_thumbs {
            unsafe {
                let mut union_rgn = windows::Win32::Graphics::Gdi::HRGN::default();
                for r in &live_thumb_rects_px {
                    let rw = (r.right - r.left).max(2);
                    let rh = (r.bottom - r.top).max(2);
                    let er = card_rad_px.min(rw / 4).min(rh / 4).max(2);
                    let diam = (er * 2 + 1).clamp(2, rw.min(rh));
                    let part =
                        CreateRoundRectRgn(r.left, r.top, r.right + 1, r.bottom + 1, diam, diam);
                    if !part.is_invalid() {
                        if union_rgn.is_invalid() {
                            union_rgn = part;
                        } else {
                            let _ = CombineRgn(union_rgn, union_rgn, part, RGN_OR);
                            let _ = DeleteObject(part);
                        }
                    }
                }
                if !union_rgn.is_invalid() && SetWindowRgn(self.thumb_hwnd, union_rgn, false) == 0 {
                    let _ = DeleteObject(union_rgn);
                }
            }
        }

        // Update optional backdrop window behind `thumb_hwnd` so outer frame & header stay blurred
        // while live DWM thumbnail pixels stay razor-sharp and unblurred.
        if let Some(ref mut rb) = self.win11_blur {
            if blur_on {
                rb.set_opacity(self.presence.value.clamp(0.0, 1.0));
                rb.set_dark(self.theme.dark_mode);
                rb.update_pill(0.0, 0.0, w_px as f32, h_px as f32, rad_px as f32);
            } else {
                rb.set_visible(false);
            }
        }
        if let Some(ref bd) = self.win10_backdrop {
            bd.set_blur_enabled(blur_on, self.theme.dark_mode);
        }

        // Atomic 3-HWND z-order stack (TOP -> BOTTOM): overlay_hwnd -> thumb_hwnd -> backdrop_hwnd.
        // Strict Render/Present BEFORE `SWP_SHOWWINDOW` & apply Win10 region before show so
        // zero unrendered/square frame flashes.
        self.render_overlay();
        self.apply_presence();
        let y_px = y_px + self.slide_px();
        self.placed_px = (x_px, y_px);
        unsafe {
            if blur_on && self.win10_backdrop.is_some() {
                if let Some(ref bd) = self.win10_backdrop {
                    glass_gfx::apply_rounded_window_region(bd.hwnd, w_px, h_px, rad_px);
                }
            }
            let bd_hwnd_opt = if self.win11_blur.is_some() && blur_on {
                self.backdrop_hwnd
            } else if blur_on {
                self.win10_backdrop.as_ref().map(|b| b.hwnd)
            } else {
                None
            };
            let count = 1 + i32::from(show_thumbs) + i32::from(bd_hwnd_opt.is_some());
            let deferred_ok = BeginDeferWindowPos(count)
                .and_then(|mut hdwp| {
                    hdwp = DeferWindowPos(
                        hdwp,
                        self.overlay_hwnd,
                        HWND_TOPMOST,
                        x_px,
                        y_px,
                        w_px,
                        h_px,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    )?;
                    let mut z_after = self.overlay_hwnd;
                    if show_thumbs {
                        hdwp = DeferWindowPos(
                            hdwp,
                            self.thumb_hwnd,
                            z_after,
                            x_px,
                            y_px,
                            w_px,
                            h_px,
                            SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        )?;
                        z_after = self.thumb_hwnd;
                    }
                    if let Some(bd_h) = bd_hwnd_opt {
                        hdwp = DeferWindowPos(
                            hdwp,
                            bd_h,
                            z_after,
                            x_px,
                            y_px,
                            w_px,
                            h_px,
                            SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        )?;
                    }
                    EndDeferWindowPos(hdwp)
                })
                .is_ok();
            if !deferred_ok {
                let _ = SetWindowPos(
                    self.overlay_hwnd,
                    HWND_TOPMOST,
                    x_px,
                    y_px,
                    w_px,
                    h_px,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                let mut z_after = self.overlay_hwnd;
                if show_thumbs {
                    let _ = SetWindowPos(
                        self.thumb_hwnd,
                        z_after,
                        x_px,
                        y_px,
                        w_px,
                        h_px,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                    z_after = self.thumb_hwnd;
                }
                if let Some(bd_h) = bd_hwnd_opt {
                    let _ = SetWindowPos(
                        bd_h,
                        z_after,
                        x_px,
                        y_px,
                        w_px,
                        h_px,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                }
            }
            if !show_thumbs {
                let _ = ShowWindow(self.thumb_hwnd, SW_HIDE);
            }
            if !blur_on {
                if let Some(h) = self.backdrop_hwnd {
                    let _ = ShowWindow(h, SW_HIDE);
                }
                if let Some(ref bd) = self.win10_backdrop {
                    bd.hide();
                }
            }
        }
    }

    pub(crate) fn fit_thumb_rect_for_sizes(
        src_w: i32,
        src_h: i32,
        box_l: i32,
        box_t: i32,
        box_r: i32,
        box_b: i32,
    ) -> RECT {
        let box_w = (box_r - box_l).max(1);
        let box_h = (box_b - box_t).max(1);
        if src_w > 0 && src_h > 0 {
            let scale = (box_w as f32 / src_w as f32).min(box_h as f32 / src_h as f32);
            let fit_w = ((src_w as f32 * scale).round() as i32).clamp(1, box_w);
            let fit_h = ((src_h as f32 * scale).round() as i32).clamp(1, box_h);
            let l = box_l + (box_w - fit_w) / 2;
            let t = box_t + (box_h - fit_h) / 2;
            return RECT {
                left: l,
                top: t,
                right: l + fit_w,
                bottom: t + fit_h,
            };
        }
        RECT {
            left: box_l,
            top: box_t,
            right: box_r,
            bottom: box_b,
        }
    }

    unsafe fn fit_thumb_rect(
        thumb: isize,
        src_hwnd: HWND,
        box_l: i32,
        box_t: i32,
        box_r: i32,
        box_b: i32,
    ) -> RECT {
        if let Ok(SIZE { cx, cy }) = DwmQueryThumbnailSourceSize(thumb) {
            if cx > 0 && cy > 0 {
                return Self::fit_thumb_rect_for_sizes(cx, cy, box_l, box_t, box_r, box_b);
            }
        }
        let mut client = RECT::default();
        if !src_hwnd.0.is_null()
            && !IsIconic(src_hwnd).as_bool()
            && GetClientRect(src_hwnd, &mut client).is_ok()
        {
            let cw = client.right - client.left;
            let ch = client.bottom - client.top;
            if cw > 0 && ch > 0 {
                return Self::fit_thumb_rect_for_sizes(cw, ch, box_l, box_t, box_r, box_b);
            }
        }
        Self::fit_thumb_rect_for_sizes(0, 0, box_l, box_t, box_r, box_b)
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

    fn render_overlay(&mut self) {
        if !self.visible {
            return;
        }
        let Some(ref surface) = self.surface else {
            return;
        };
        let ctx = &surface.d2d_ctx;
        let theme = glass_gfx::theme_with_appearance(
            &self.theme,
            glass_core::adaptive_is_dark(self.theme.dark_mode, self.backdrop_luma),
        );
        let mut tokens = DesignTokens::from_theme_with_system(
            &theme,
            &glass_core::AnimationConfig::default(),
            theme.dark_mode,
            false,
            !self.effective_blur,
        );
        tokens.backdrop = self.backdrop_luma;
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
            // Single-layer neutral crystal shell (`R_COMPACT = 18 DIP`, `SurfaceRole::FloatingPopover`).
            let shell_fill = if tokens.effects.high_contrast || !self.effective_blur {
                let mut c = tokens.popover_bg;
                c.a = if tokens.dark { 0.90 } else { 0.94 };
                c
            } else {
                tokens.popover_glass()
            };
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
            if let Ok(tb) = surface.get_or_create_brush(shell_fill) {
                ctx.FillRoundedRectangle(&tray_rr, &tb);
            }

            let Ok(rim_idle) = surface.get_or_create_brush(tokens.border) else {
                return;
            };
            let Ok(active_dot_b) = surface.get_or_create_brush(tokens.success) else {
                return;
            };
            let Ok(active_dot_halo_b) =
                surface.get_or_create_brush(color_with_alpha(tokens.success, 0.24))
            else {
                return;
            };
            // Spandrel mask matching `shell_fill` exactly (written with `D2D1_PRIMITIVE_BLEND_COPY`
            // so it never double-alpha blends over the tray background!) so square 90-degree
            // DWM thumbnail corners never poke past the concentric 10 DIP thumbnail cutout.
            let Ok(corner_mask_b) = surface.get_or_create_brush(shell_fill) else {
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
            // Floating media capsule (`84%` tinted neutral glass per Sheet 07 Card 7D).
            let media_pill_fill = if tokens.dark {
                D2D1_COLOR_F {
                    r: 26.0 / 255.0,
                    g: 26.0 / 255.0,
                    b: 28.0 / 255.0,
                    a: 0.84,
                }
            } else {
                D2D1_COLOR_F {
                    r: 245.0 / 255.0,
                    g: 246.0 / 255.0,
                    b: 248.0 / 255.0,
                    a: 0.86,
                }
            };
            let Ok(pill_bg) = surface.get_or_create_brush(media_pill_fill) else {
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
            let (title_font, badge_font) = {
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
                    let title_size = (if self.compact_mode {
                        glass_core::T_CAPTION
                    } else {
                        glass_core::T_SECONDARY
                    }) * scale;
                    let (Ok(tf), Ok(bf)) = (
                        surface.create_font_ex(
                            title_size,
                            FontWeight::Medium,
                            TextAlign::Leading,
                            false,
                        ),
                        surface.create_font_ex(
                            glass_core::T_CAPTION * scale,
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
                        badge_font: bf,
                    });
                }
                let Some(ref cf) = *slot else {
                    return;
                };
                (cf.title_font.clone(), cf.badge_font.clone())
            };

            let hdr_h = self.header_height();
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
                let inner_vp_rad = card_rad;

                // Subtle press tint only when actively clicking a preview card (ZERO dark slate well,
                // ZERO opaque header band gradient, ZERO divider line, ZERO double border!).
                if is_card_pressed {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: cr,
                            radiusX: card_rad,
                            radiusY: card_rad,
                        },
                        &pill_press,
                    );
                }

                // Mask sharp 90-degree corners of the live DWM thumbnail behind overlay_hwnd,
                // then punch a crisp transparent concentric 10 DIP rounded cutout.
                if let Some(Some(td)) = self.thumb_rects_dip.get(slot).copied() {
                    let vp_clip = D2D_RECT_F {
                        left: cr.left,
                        top: cr.top + hdr_h,
                        right: cr.right,
                        bottom: cr.bottom,
                    };
                    ctx.PushAxisAlignedClip(&vp_clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                    ctx.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY);
                    ctx.FillRectangle(&td, &corner_mask_b);

                    let tw = (td.right - td.left).max(1.0);
                    let th = (td.bottom - td.top).max(1.0);
                    let t_rad = inner_vp_rad.min(tw * 0.25).min(th * 0.25);
                    let cutout_rr = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: td.left.max(vp_clip.left),
                            top: td.top.max(vp_clip.top),
                            right: td.right.min(vp_clip.right),
                            bottom: td.bottom.min(vp_clip.bottom),
                        },
                        radiusX: t_rad,
                        radiusY: t_rad,
                    };
                    ctx.FillRoundedRectangle(&cutout_rr, &clear_b);
                    ctx.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
                    ctx.PopAxisAlignedClip();
                } else {
                    // Clean translucent Glass fallback card when thumbnail is unavailable / 0×0 / occluded.
                    let fb_r = D2D_RECT_F {
                        left: cr.left + 6.0,
                        top: cr.top + hdr_h + 2.0,
                        right: (cr.right - 6.0).max(cr.left + 12.0),
                        bottom: (cr.bottom - 6.0).max(cr.top + hdr_h + 10.0),
                    };
                    let fb_rr = D2D1_ROUNDED_RECT {
                        rect: fb_r,
                        radiusX: 8.0,
                        radiusY: 8.0,
                    };
                    if let Ok(fb_b) = surface.get_or_create_brush(tokens.surface_hover) {
                        ctx.FillRoundedRectangle(&fb_rr, &fb_b);
                    }
                    let fb_lbl = if win.is_minimized {
                        self.lang.t("widgets.minimized")
                    } else {
                        win.exe_name.as_str()
                    };
                    let fw: Vec<u16> = fb_lbl.encode_utf16().collect();
                    ctx.DrawText(
                        &fw,
                        &badge_font,
                        &fb_r,
                        &text_sec_b,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                    );
                }

                // Clean compact header sitting directly on the neutral crystal shell:
                // status dot + title + circular frosted hover close `×` (Sheet 07 Card 7D).
                let hdr_cy = cr.top + hdr_h * 0.5;
                let dot_x = cr.left + 8.0;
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
                        &active_dot_halo_b,
                    );
                    ctx.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F {
                                x: dot_x,
                                y: hdr_cy,
                            },
                            radiusX: 2.8,
                            radiusY: 2.8,
                        },
                        &active_dot_b,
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
                    cr.right - 26.0
                } else {
                    cr.right - 6.0
                };
                let title_rect = D2D_RECT_F {
                    left: cr.left + 17.0,
                    top: cr.top,
                    right: title_right.max(cr.left + 22.0),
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

                // Circular frosted hover close (×) button integrated cleanly on the header right.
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

                let show_media = self.media_controls_enabled
                    && is_media_window(&win.exe_path, &win.title)
                    && self
                        .thumb_rects_dip
                        .get(slot)
                        .and_then(|o| *o)
                        .map(|b| (b.right - b.left) >= 84.0)
                        .unwrap_or(false);
                if show_media {
                    // Floating frosted glass media playback pill (⏮  ▶/⏸  ⏭) dead-center over viewport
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

                    let glyph_col = if tokens.dark {
                        D2D1_COLOR_F {
                            r: 1.0,
                            g: 1.0,
                            b: 1.0,
                            a: 0.95,
                        }
                    } else {
                        tokens.text
                    };
                    let cy = (pill.top + pill.bottom) * 0.5;
                    let pcx = (prev_r.left + prev_r.right) * 0.5;
                    let mcx = (play_r.left + play_r.right) * 0.5;
                    let ncx = (next_r.left + next_r.right) * 0.5;
                    let _ = glass_gfx::draw_vec_media_prev(surface, pcx, cy, 12.0, glyph_col);
                    let _ = if self.media_playing {
                        glass_gfx::draw_vec_media_pause(surface, mcx, cy, 13.0, glyph_col)
                    } else {
                        glass_gfx::draw_vec_media_play(surface, mcx, cy, 13.0, glyph_col)
                    };
                    let _ = glass_gfx::draw_vec_media_next(surface, ncx, cy, 12.0, glyph_col);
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
                    let _ = glass_gfx::draw_vec_chevron_left(
                        surface,
                        (lr.left + lr.right) * 0.5,
                        (lr.top + lr.bottom) * 0.5,
                        13.0,
                        glass_gfx::brush_ink(&text_b),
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
                    let _ = glass_gfx::draw_vec_chevron_right(
                        surface,
                        (rr_nav.left + rr_nav.right) * 0.5,
                        (rr_nav.top + rr_nav.bottom) * 0.5,
                        13.0,
                        glass_gfx::brush_ink(&text_b),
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

        if let Err(e) = frame.finish_immediate(surface) {
            let hwnd = self.overlay_hwnd;
            if let Some(ref mut s) = self.surface {
                let _ = s.recover_after_error(hwnd, e.code().0);
            }
        }
    }

    fn is_cursor_inside_strip(&self) -> bool {
        if !self.visible {
            return false;
        }
        let mut pt = POINT::default();
        let mut wr = RECT::default();
        let live_rect = unsafe {
            if GetCursorPos(&mut pt).is_err() {
                return false;
            }
            if GetWindowRect(self.overlay_hwnd, &mut wr).is_ok()
                && wr.right > wr.left
                && wr.bottom > wr.top
            {
                (wr.left, wr.top, wr.right, wr.bottom)
            } else {
                let (x, y, w, h) = self.win_rect_px;
                (x, y, x + w, y + h)
            }
        };
        is_cursor_inside_dock_preview_corridor(
            (pt.x, pt.y),
            live_rect,
            self.hovered_icon_rect_px,
            self.dpi,
        )
    }

    fn arm_watchdog(&mut self) {
        let fg_raw = unsafe { GetForegroundWindow().0 as isize };
        self.watchdog.reset_for_show(self.hide_delay_ms, fg_raw);
        unsafe {
            // Flush stale LSB press latches so only taps/clicks occurring AFTER preview opened trigger hide.
            let _ = GetAsyncKeyState(VK_ESCAPE.0 as i32);
            let _ = GetAsyncKeyState(VK_LBUTTON.0 as i32);
            let _ = GetAsyncKeyState(VK_RBUTTON.0 as i32);
            if !self.watchdog_timer_armed {
                let _ = SetTimer(
                    self.overlay_hwnd,
                    TIMER_PREVIEW_WATCHDOG,
                    PREVIEW_WATCHDOG_INTERVAL_MS,
                    None,
                );
                self.watchdog_timer_armed = true;
            }
        }
    }

    fn poll_watchdog_now(&mut self) {
        if !self.visible {
            if self.watchdog_timer_armed {
                unsafe {
                    let _ = KillTimer(self.overlay_hwnd, TIMER_PREVIEW_WATCHDOG);
                }
                self.watchdog_timer_armed = false;
            }
            return;
        }
        let inside = self.is_cursor_inside_strip();
        let key_mask = 0x8001u16 as i16;
        let (esc_pressed, btn_down, fg_raw) = unsafe {
            (
                (GetAsyncKeyState(VK_ESCAPE.0 as i32) & key_mask) != 0,
                (GetAsyncKeyState(VK_LBUTTON.0 as i32) & key_mask) != 0
                    || (GetAsyncKeyState(VK_RBUTTON.0 as i32) & key_mask) != 0,
                GetForegroundWindow().0 as isize,
            )
        };
        if self
            .watchdog
            .evaluate_tick(monotonic_ms(), inside, btn_down, esc_pressed, fg_raw)
        {
            self.hide();
        }
    }

    fn is_animating(&self) -> bool {
        self.gliding || self.fading
    }

    fn start_fade(&mut self, open: bool) {
        self.presence.config = glass_gfx::popover_spring(open);
        self.presence.set_target(if open { 1.0 } else { 0.0 });
        if !self.is_animating() {
            self.last_motion_at = std::time::Instant::now();
        }
        self.fading = true;
    }

    fn step_motion(&mut self) -> bool {
        if !self.is_animating() {
            return false;
        }
        let now = std::time::Instant::now();
        let dt = (now - self.last_motion_at).as_secs_f32();
        let dt = glass_gfx::FrameClock::clamp_dt(dt);
        self.last_motion_at = now;
        if self.gliding {
            self.gliding = self.glide_x.step(dt);
            self.win_rect_px.0 = self.glide_x.value.round() as i32;
        }
        if self.fading {
            self.fading = glass_gfx::global_motion().step_presence(&mut self.presence, dt);
            if !self.fading && !self.visible {
                self.finish_hide();
                return false;
            }
            self.apply_presence();
        }
        self.place_windows();
        self.is_animating()
    }

    fn thumb_opacity(win: &WindowInfo, presence: f32) -> u8 {
        let full = if win.is_minimized { 215.0 } else { 255.0 };
        (full * presence.clamp(0.0, 1.0)).round() as u8
    }

    /// The preview comes up from the Dock.
    fn slide_px(&self) -> i32 {
        let left = 1.0 - glass_gfx::global_motion().travel(self.presence.value.clamp(0.0, 1.0));
        dip_to_px(glass_gfx::POPOVER_ENTER_SLIDE_DIP * left, self.dpi)
    }

    /// Fades the frame, the live thumbnails and the blur together: they are three windows.
    fn apply_presence(&mut self) {
        let presence = self.presence.value.clamp(0.0, 1.0);
        if let Some(ref mut surface) = self.surface {
            if surface
                .set_visual_transform_and_opacity(1.0, 1.0, 0.0, 0.0, 0.0, 0.0, presence)
                .is_err()
            {
                // Without a working device nothing can fade: go straight to the end.
                self.presence.snap(self.presence.target);
            }
        }
        let presence = self.presence.value;
        if let Some(ref mut rb) = self.win11_blur {
            rb.set_opacity(presence.clamp(0.0, 1.0));
        }
        for (slot, &thumb) in self.thumbs.iter().enumerate() {
            let Some(win) = self.windows.get(self.scroll_offset + slot) else {
                break;
            };
            if thumb == 0 {
                continue;
            }
            let props = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_OPACITY,
                opacity: Self::thumb_opacity(win, presence),
                ..Default::default()
            };
            // SAFETY: `thumb` is registered and `props` outlives the call. It fails only when the
            // source window has just closed, and then the thumbnail is empty anyway.
            let _ = unsafe { DwmUpdateThumbnailProperties(thumb, &props) };
        }
    }

    fn place_windows(&mut self) {
        let (x_px, y_px, w_px, h_px) = self.win_rect_px;
        let y_px = y_px + self.slide_px();
        if self.placed_px == (x_px, y_px) {
            return;
        }
        self.placed_px = (x_px, y_px);
        let show_thumbs = self.thumbs.iter().any(|&t| t != 0);
        let bd_hwnd_opt = self
            .win11_blur
            .as_ref()
            .and(self.backdrop_hwnd)
            .or_else(|| self.win10_backdrop.as_ref().map(|b| b.hwnd));
        unsafe {
            let count = 1 + i32::from(show_thumbs) + i32::from(bd_hwnd_opt.is_some());
            let deferred_ok = BeginDeferWindowPos(count)
                .and_then(|mut hdwp| {
                    hdwp = DeferWindowPos(
                        hdwp,
                        self.overlay_hwnd,
                        HWND_TOPMOST,
                        x_px,
                        y_px,
                        w_px,
                        h_px,
                        SWP_NOACTIVATE,
                    )?;
                    let mut z_after = self.overlay_hwnd;
                    if show_thumbs {
                        hdwp = DeferWindowPos(
                            hdwp,
                            self.thumb_hwnd,
                            z_after,
                            x_px,
                            y_px,
                            w_px,
                            h_px,
                            SWP_NOACTIVATE,
                        )?;
                        z_after = self.thumb_hwnd;
                    }
                    if let Some(bh) = bd_hwnd_opt {
                        hdwp = DeferWindowPos(
                            hdwp,
                            bh,
                            z_after,
                            x_px,
                            y_px,
                            w_px,
                            h_px,
                            SWP_NOACTIVATE,
                        )?;
                    }
                    EndDeferWindowPos(hdwp)
                })
                .is_ok();
            if !deferred_ok {
                let _ = SetWindowPos(
                    self.overlay_hwnd,
                    HWND_TOPMOST,
                    x_px,
                    y_px,
                    w_px,
                    h_px,
                    SWP_NOACTIVATE,
                );
                let mut z_after = self.overlay_hwnd;
                if show_thumbs {
                    let _ = SetWindowPos(
                        self.thumb_hwnd,
                        z_after,
                        x_px,
                        y_px,
                        w_px,
                        h_px,
                        SWP_NOACTIVATE,
                    );
                    z_after = self.thumb_hwnd;
                }
                if let Some(bh) = bd_hwnd_opt {
                    let _ = SetWindowPos(bh, z_after, x_px, y_px, w_px, h_px, SWP_NOACTIVATE);
                }
            }
        }
    }

    /// Starts the way out. The windows go in [`Self::finish_hide`], when the fade is over.
    fn hide(&mut self) {
        if !self.visible {
            if !self.fading {
                self.finish_hide();
            }
            return;
        }
        self.visible = false;
        self.gliding = false;
        self.hovered_icon_rect_px = None;
        self.hover = HoverTarget::None;
        self.pressed = HoverTarget::None;
        self.tracking_mouse = false;
        self.stop_timers();
        self.start_fade(false);
    }

    fn stop_timers(&mut self) {
        self.watchdog.outside_since_ms = None;
        self.watchdog.last_move_px = None;
        // SAFETY: Timers of our own window; killing one that is not set does nothing.
        unsafe {
            let _ = KillTimer(self.overlay_hwnd, TIMER_LEAVE_CHECK);
            let _ = KillTimer(self.overlay_hwnd, TIMER_PREVIEW_WATCHDOG);
        }
        self.leave_timer_armed = false;
        self.watchdog_timer_armed = false;
    }

    fn finish_hide(&mut self) {
        self.unregister_all_thumbs();
        self.windows.clear();
        self.group_key.clear();
        self.hovered_icon_rect_px = None;
        self.hover = HoverTarget::None;
        self.pressed = HoverTarget::None;
        self.gliding = false;
        self.tracking_mouse = false;
        self.stop_timers();
        self.fading = false;
        self.presence.snap(0.0);
        if let Some(ref mut rb) = self.win11_blur {
            rb.set_visible(false);
        }
        if let Some(ref bd) = self.win10_backdrop {
            bd.hide();
        }
        unsafe {
            if self.visible || IsWindowVisible(self.overlay_hwnd).as_bool() {
                let _ = ShowWindow(self.overlay_hwnd, SW_HIDE);
            }
            if self.visible || IsWindowVisible(self.thumb_hwnd).as_bool() {
                let _ = ShowWindow(self.thumb_hwnd, SW_HIDE);
                let _ = SetWindowPos(self.thumb_hwnd, HWND::default(), 0, 0, 1, 1, SWP_NOACTIVATE);
            }
            if let Some(bd_h) = self.backdrop_hwnd {
                if self.visible || IsWindowVisible(bd_h).as_bool() {
                    let _ = ShowWindow(bd_h, SW_HIDE);
                }
            }
        }
        self.visible = false;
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
        match msg {
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => {
                // Leave client surface untouched so DWM thumbnails composite cleanly without black brush.
                let mut ps = PAINTSTRUCT::default();
                let _ = BeginPaint(hwnd, &mut ps);
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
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
    if glass_gfx::is_user_input(msg) {
        let closing = STRIP.with(|c| {
            c.try_borrow()
                .ok()
                .and_then(|g| g.as_ref().map(|s| !s.visible))
                .unwrap_or(false)
        });
        if closing {
            return glass_gfx::ignore_input_while_closing(msg);
        }
    }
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
                        if !st.visible || !st.watchdog.accept_mouse_move((x_px, y_px)) {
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
                        let _ = KillTimer(hwnd, TIMER_LEAVE_CHECK);
                        st.watchdog.outside_since_ms = None;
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
                        if !st.leave_timer_armed {
                            let _ = SetTimer(
                                hwnd,
                                TIMER_LEAVE_CHECK,
                                st.hide_delay_ms.clamp(60, 800),
                                None,
                            );
                            st.leave_timer_armed = true;
                        }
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
                            st.leave_timer_armed = false;
                            if !st.is_cursor_inside_strip() {
                                st.hide();
                            } else if st.visible && !st.watchdog_timer_armed {
                                let _ = SetTimer(
                                    hwnd,
                                    TIMER_PREVIEW_WATCHDOG,
                                    PREVIEW_WATCHDOG_INTERVAL_MS,
                                    None,
                                );
                                st.watchdog_timer_armed = true;
                            }
                        }
                    }
                });
            } else if wparam.0 == TIMER_PREVIEW_WATCHDOG {
                STRIP.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.poll_watchdog_now();
                        }
                    }
                });
            }
            LRESULT(0)
        }
        windows::Win32::UI::WindowsAndMessaging::WM_MOUSEWHEEL => {
            let raw_delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            let delta = glass_gfx::wheel_notches(hwnd.0 as isize, raw_delta);
            if delta == 0 {
                return LRESULT(0);
            }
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
        WM_MBUTTONDOWN => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            STRIP.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let xd = px_to_dip(x_px, st.dpi);
                        let yd = px_to_dip(y_px, st.dpi);
                        st.mbutton_down_slot = match st.hit_test(xd, yd) {
                            HoverTarget::Card(s)
                            | HoverTarget::CloseBtn(s)
                            | HoverTarget::MediaPrev(s)
                            | HoverTarget::MediaPlay(s)
                            | HoverTarget::MediaNext(s) => Some(s),
                            _ => None,
                        };
                    }
                }
            });
            LRESULT(0)
        }
        WM_MBUTTONUP => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let close_target = STRIP.with(|c| {
                let Ok(mut guard) = c.try_borrow_mut() else {
                    return None;
                };
                let st = guard.as_mut()?;
                let down_slot = st.mbutton_down_slot.take();
                let xd = px_to_dip(x_px, st.dpi);
                let yd = px_to_dip(y_px, st.dpi);
                match st.hit_test(xd, yd) {
                    HoverTarget::Card(slot)
                    | HoverTarget::CloseBtn(slot)
                    | HoverTarget::MediaPrev(slot)
                    | HoverTarget::MediaPlay(slot)
                    | HoverTarget::MediaNext(slot)
                        if down_slot.is_none() || down_slot == Some(slot) =>
                    {
                        let idx = st.scroll_offset + slot;
                        if idx < st.windows.len() {
                            let target_hwnd = st.windows[idx].hwnd;
                            st.windows.remove(idx);
                            st.rebuild_geometry_and_thumbs();
                            Some(target_hwnd)
                        } else {
                            None
                        }
                    }
                    _ => None,
                }
            });
            if let Some(target_hwnd) = close_target {
                close_window(target_hwnd);
            }
            LRESULT(0)
        }
        windows::Win32::UI::WindowsAndMessaging::WM_LBUTTONUP => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut release_cap = false;
            let mut activate_hwnd: Option<isize> = None;
            let mut close_hwnd: Option<isize> = None;
            let mut media_cmd: u8 = 0;
            STRIP.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let prev_pressed = st.pressed;
                        st.pressed = HoverTarget::None;
                        release_cap = prev_pressed != HoverTarget::None;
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
                                    activate_hwnd = Some(w.hwnd);
                                    st.hide();
                                }
                            }
                            HoverTarget::CloseBtn(slot) => {
                                let idx = st.scroll_offset + slot;
                                if idx < st.windows.len() {
                                    close_hwnd = Some(st.windows[idx].hwnd);
                                    st.windows.remove(idx);
                                    st.rebuild_geometry_and_thumbs();
                                }
                            }
                            HoverTarget::MediaPrev(_) => {
                                media_cmd = 1;
                                st.render_overlay();
                            }
                            HoverTarget::MediaPlay(_) => {
                                media_cmd = 2;
                                st.render_overlay();
                            }
                            HoverTarget::MediaNext(_) => {
                                media_cmd = 3;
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
            // Execute all external Win32 calls strictly AFTER releasing `STRIP` RefCell borrow.
            if release_cap {
                let _ = ReleaseCapture();
            }
            if let Some(h) = activate_hwnd {
                activate_or_toggle_window(h);
            }
            if let Some(h) = close_hwnd {
                close_window(h);
            }
            match media_cmd {
                1 => media_prev(),
                2 => media_play_pause(),
                3 => media_next(),
                _ => {}
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Interactive multi-window live DWM Thumbnail preview strip managed by the Dock.
pub struct DwmPreviewPopup {
    backdrop_hwnd: Option<HWND>,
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
                let already = reg.try_borrow().map(|g| *g).unwrap_or(false);
                if !already {
                    let arrow = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
                    let wc0 = WNDCLASSEXW {
                        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                        lpfnWndProc: Some(thumb_host_wnd_proc),
                        hInstance: hinstance.into(),
                        hCursor: arrow,
                        hbrBackground: HBRUSH::default(),
                        lpszClassName: w!("GlassShellDwmPreviewBackdrop"),
                        ..Default::default()
                    };
                    RegisterClassExW(&wc0);

                    let wc1 = WNDCLASSEXW {
                        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                        lpfnWndProc: Some(thumb_host_wnd_proc),
                        hInstance: hinstance.into(),
                        hCursor: arrow,
                        hbrBackground: HBRUSH::default(),
                        lpszClassName: w!("GlassShellDwmPreviewHost"),
                        ..Default::default()
                    };
                    RegisterClassExW(&wc1);

                    let wc2 = WNDCLASSEXW {
                        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                        lpfnWndProc: Some(overlay_wnd_proc),
                        hInstance: hinstance.into(),
                        hCursor: arrow,
                        hbrBackground: HBRUSH::default(),
                        lpszClassName: w!("GlassShellDwmPreviewOverlay"),
                        ..Default::default()
                    };
                    RegisterClassExW(&wc2);
                    if let Ok(mut g) = reg.try_borrow_mut() {
                        *g = true;
                    }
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

            let tier = os_backdrop_tier();
            let mut backdrop_guard: Option<HwndGuard> = None;
            let mut win11_blur: Option<RoundedBlurBackdrop> = None;
            let mut win10_backdrop: Option<GlassBackdropWindow> = None;
            if tier == OsBackdropTier::Win11RoundedBlur {
                if let Ok(bh) = CreateWindowExW(
                    WS_EX_NOREDIRECTIONBITMAP
                        | WS_EX_TOOLWINDOW
                        | WS_EX_NOACTIVATE
                        | WS_EX_TRANSPARENT
                        | WS_EX_TOPMOST,
                    w!("GlassShellDwmPreviewBackdrop"),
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
                ) {
                    if let Ok(rb) = RoundedBlurBackdrop::new(
                        bh,
                        glass_core::SurfaceRole::FloatingPopover.blur_dip(),
                    ) {
                        win11_blur = Some(rb);
                        backdrop_guard = Some(HwndGuard(bh));
                    } else {
                        let _ = DestroyWindow(bh);
                    }
                }
            }
            if win11_blur.is_none() && tier != OsBackdropTier::BasicFallback {
                win10_backdrop = GlassBackdropWindow::new_with_blur(dark_mode, theme.blur_enabled);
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

            let backdrop_hwnd = backdrop_guard.map(|g| g.take());
            let thumb_hwnd = thumb_guard.take();
            let overlay_hwnd = overlay_guard.take();
            let dpi = (GetDpiForWindow(overlay_hwnd) as f32).max(96.0);

            let layout = compute_strip_layout(
                1,
                1920.0,
                cfg.preview_card_size,
                cfg.preview_compact_mode,
                cfg.preview_max_visible,
            );

            STRIP.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    *g = Some(PreviewStripState {
                        backdrop_luma: None,
                        backdrop_hwnd,
                        win11_blur,
                        win10_backdrop,
                        thumb_hwnd,
                        overlay_hwnd,
                        surface: None,
                        cached_fonts: RefCell::new(None),
                        dpi,
                        theme: theme.clone(),
                        lang: glass_core::UiLang::En,
                        effective_blur: theme.blur_enabled,
                        media_controls_enabled: cfg.preview_media_controls,
                        media_playing: false,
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
                        hovered_icon_rect_px: None,
                        watchdog: PreviewHideWatchdog::new(cfg.preview_hide_delay_ms, 0),
                        hover: HoverTarget::None,
                        pressed: HoverTarget::None,
                        mbutton_down_slot: None,
                        glide_x: Spring::new(0.0, glass_gfx::snappy_spring(true)),
                        gliding: false,
                        presence: Spring::new(0.0, glass_gfx::popover_spring(true)),
                        fading: false,
                        placed_px: (0, 0),
                        last_motion_at: std::time::Instant::now(),
                        tracking_mouse: false,
                        watchdog_timer_armed: false,
                        leave_timer_armed: false,
                        visible: false,
                        group_key: String::new(),
                    });
                }
            });

            Some(Self {
                backdrop_hwnd,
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

    pub fn set_language(&self, lang: glass_core::UiLang) {
        STRIP.with(|c| {
            if let Ok(mut guard) = c.try_borrow_mut() {
                if let Some(st) = guard.as_mut() {
                    st.lang = lang;
                }
            }
        });
    }

    pub fn update_settings_themed_ex(
        &self,
        cfg: &DockConfig,
        theme: &ThemeConfig,
        effective_blur: bool,
    ) {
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
                    st.watchdog.hide_delay_ms = cfg.preview_hide_delay_ms.clamp(60, 800);
                    if let Some(ref bd) = st.win10_backdrop {
                        bd.set_blur_enabled(
                            effective_blur
                                && !DesignTokens::from_theme(theme).effects.high_contrast,
                            theme.dark_mode,
                        );
                    }
                    if st.visible {
                        st.rebuild_geometry_and_thumbs();
                    }
                }
            }
        });
    }

    /// The middle media button shows what a click does: pause or play.
    pub fn set_media_playing(&self, playing: bool) {
        STRIP.with(|c| {
            if let Ok(mut guard) = c.try_borrow_mut() {
                if let Some(st) = guard.as_mut() {
                    if st.media_playing != playing {
                        st.media_playing = playing;
                        st.render_overlay();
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
        self.show_for_windows_with_icon_rect(
            group_key,
            windows,
            anchor_x_px,
            anchor_bottom_px,
            None,
        );
    }

    pub fn show_for_windows_with_icon_rect(
        &self,
        group_key: &str,
        windows: &[WindowInfo],
        anchor_x_px: i32,
        anchor_bottom_px: i32,
        icon_rect_px: Option<(i32, i32, i32, i32)>,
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
                        st.hovered_icon_rect_px = icon_rect_px;
                        st.watchdog.outside_since_ms = None;
                        let dx = (st.anchor_x_px - anchor_x_px).abs();
                        let dy = (st.anchor_bottom_px - anchor_bottom_px).abs();
                        let meta_changed = st.windows.iter().zip(windows.iter()).any(|(a, b)| {
                            a.title != b.title
                                || a.is_active != b.is_active
                                || a.is_minimized != b.is_minimized
                        });
                        if dy > 12 {
                            st.anchor_x_px = anchor_x_px;
                            st.anchor_bottom_px = anchor_bottom_px;
                            st.windows = windows.to_vec();
                            st.rebuild_geometry_and_thumbs();
                            st.arm_watchdog();
                        } else {
                            if dx > 4 {
                                st.anchor_x_px = anchor_x_px;
                                let mon = monitor_from_point(POINT {
                                    x: anchor_x_px,
                                    y: st.anchor_bottom_px,
                                });
                                let margin_px = dip_to_px(10.0, st.dpi);
                                let (target_x, _, _, _) = clamp_popup_rect_in_work_area(
                                    anchor_x_px,
                                    st.anchor_bottom_px,
                                    st.win_rect_px.2.max(120),
                                    st.win_rect_px.3.max(80),
                                    mon.work_rect,
                                    margin_px,
                                    PopupAlignX::CenterOnAnchor,
                                    PopupAlignY::AboveAnchor,
                                );
                                if (target_x - st.win_rect_px.0).abs() > 2 {
                                    st.glide_x.config = glass_gfx::snappy_spring(true);
                                    if !st.gliding {
                                        st.glide_x.snap(st.win_rect_px.0 as f32);
                                        if !st.fading {
                                            st.last_motion_at = std::time::Instant::now();
                                        }
                                    }
                                    st.glide_x.set_target(target_x as f32);
                                    st.gliding = true;
                                }
                            }
                            if meta_changed {
                                st.windows = windows.to_vec();
                                st.render_overlay();
                            }
                        }
                        return;
                    }

                    let prev_visible = st.visible;
                    let prev_x = st.win_rect_px.0;
                    st.group_key = group_key.to_string();
                    st.windows = windows.to_vec();
                    st.scroll_offset = 0;
                    st.anchor_x_px = anchor_x_px;
                    st.anchor_bottom_px = anchor_bottom_px;
                    st.hovered_icon_rect_px = icon_rect_px;
                    st.hover = HoverTarget::None;
                    st.pressed = HoverTarget::None;
                    st.rebuild_geometry_and_thumbs();
                    let target_x = st.win_rect_px.0;
                    if prev_visible && (target_x - prev_x).abs() > 4 {
                        st.glide_x.config = glass_gfx::snappy_spring(true);
                        st.glide_x.snap(prev_x as f32);
                        st.glide_x.set_target(target_x as f32);
                        st.last_motion_at = std::time::Instant::now();
                        st.gliding = true;
                    } else {
                        st.glide_x.snap(target_x as f32);
                        st.gliding = false;
                    }
                    if st.visible {
                        if !prev_visible {
                            st.start_fade(true);
                        }
                        st.arm_watchdog();
                    }
                }
            }
        });
    }

    pub fn set_hovered_icon_rect(&self, icon_rect_px: Option<(i32, i32, i32, i32)>) {
        STRIP.with(|c| {
            if let Ok(mut guard) = c.try_borrow_mut() {
                if let Some(st) = guard.as_mut() {
                    st.hovered_icon_rect_px = icon_rect_px;
                }
            }
        });
    }

    pub fn is_animating(&self) -> bool {
        STRIP.with(|c| {
            c.try_borrow()
                .ok()
                .and_then(|g| g.as_ref().map(|s| s.is_animating()))
                .unwrap_or(false)
        })
    }

    pub fn step_frame(&self) -> bool {
        STRIP.with(|c| {
            c.try_borrow_mut()
                .ok()
                .and_then(|mut g| g.as_mut().map(|s| s.step_motion()))
                .unwrap_or(false)
        })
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

    pub fn poll_watchdog_if_visible(&self) {
        STRIP.with(|c| {
            if let Ok(mut guard) = c.try_borrow_mut() {
                if let Some(st) = guard.as_mut() {
                    if st.visible {
                        st.poll_watchdog_now();
                    }
                }
            }
        });
    }

    pub fn schedule_hide_if_left(&self) {
        STRIP.with(|c| {
            if let Ok(mut guard) = c.try_borrow_mut() {
                if let Some(st) = guard.as_mut() {
                    if st.visible {
                        let now = monotonic_ms();
                        st.watchdog.outside_since_ms.get_or_insert(now);
                        unsafe {
                            if !st.watchdog_timer_armed {
                                let _ = SetTimer(
                                    st.overlay_hwnd,
                                    TIMER_PREVIEW_WATCHDOG,
                                    PREVIEW_WATCHDOG_INTERVAL_MS,
                                    None,
                                );
                                st.watchdog_timer_armed = true;
                            }
                            if !st.leave_timer_armed {
                                let _ = SetTimer(
                                    st.overlay_hwnd,
                                    TIMER_LEAVE_CHECK,
                                    st.hide_delay_ms.clamp(60, 800),
                                    None,
                                );
                                st.leave_timer_armed = true;
                            }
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

    /// Hides without a fade, for when no more frames will come.
    pub fn hide_now(&self) {
        STRIP.with(|c| {
            if let Ok(mut guard) = c.try_borrow_mut() {
                if let Some(st) = guard.as_mut() {
                    st.finish_hide();
                }
            }
        });
    }
}

impl Drop for DwmPreviewPopup {
    fn drop(&mut self) {
        self.hide_now();
        STRIP.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                *g = None;
            }
        });
        unsafe {
            if !self.overlay_hwnd.0.is_null() && IsWindow(self.overlay_hwnd).as_bool() {
                let _ = DestroyWindow(self.overlay_hwnd);
            }
            if !self.thumb_hwnd.0.is_null() && IsWindow(self.thumb_hwnd).as_bool() {
                let _ = DestroyWindow(self.thumb_hwnd);
            }
            if let Some(bd_h) = self.backdrop_hwnd {
                if !bd_h.0.is_null() && IsWindow(bd_h).as_bool() {
                    let _ = DestroyWindow(bd_h);
                }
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

    #[test]
    fn fit_thumb_rect_preserves_aspect_with_zero_overflow_and_top_gap_free_when_matched() {
        // Exact 16:9 client fills box cleanly with zero top black strip
        let exact = PreviewStripState::fit_thumb_rect_for_sizes(1920, 1080, 10, 34, 330, 214);
        assert_eq!(exact.left, 10);
        assert_eq!(exact.top, 34);
        assert_eq!(exact.right, 330);
        assert_eq!(exact.bottom, 214);

        // Tall portrait window centers horizontally inside box bounds
        let tall = PreviewStripState::fit_thumb_rect_for_sizes(600, 1000, 10, 30, 210, 130);
        assert_eq!(tall.top, 30);
        assert_eq!(tall.bottom, 130);
        assert!(tall.left > 10 && tall.right < 210);
        assert_eq!(tall.right - tall.left, 60);

        // Unknown/zero source falls back cleanly to full box
        let fallback = PreviewStripState::fit_thumb_rect_for_sizes(0, 0, 8, 28, 200, 140);
        assert_eq!(
            (fallback.left, fallback.top, fallback.right, fallback.bottom),
            (8, 28, 200, 140)
        );
    }

    #[test]
    fn corridor_geometry_matches_preview_icon_and_bridge_only() {
        let preview = (400, 760, 800, 960);
        let icon = (560, 1000, 620, 1060);
        // Inside preview
        assert!(is_cursor_inside_dock_preview_corridor(
            (500, 840),
            preview,
            Some(icon),
            96.0
        ));
        // Inside hovered Dock icon
        assert!(is_cursor_inside_dock_preview_corridor(
            (590, 1030),
            preview,
            Some(icon),
            96.0
        ));
        // Inside narrow vertical bridge between icon and preview
        assert!(is_cursor_inside_dock_preview_corridor(
            (590, 980),
            preview,
            Some(icon),
            96.0
        ));
        // Outside left/right of bridge corridor (e.g. adjacent icon or empty desktop)
        assert!(!is_cursor_inside_dock_preview_corridor(
            (460, 980),
            preview,
            Some(icon),
            96.0
        ));
        assert!(!is_cursor_inside_dock_preview_corridor(
            (740, 980),
            preview,
            Some(icon),
            96.0
        ));
        // Far above preview / empty desktop
        assert!(!is_cursor_inside_dock_preview_corridor(
            (600, 500),
            preview,
            Some(icon),
            96.0
        ));
        // With no hovered icon rect, area below preview is outside (no permanent stuck bridge)
        assert!(!is_cursor_inside_dock_preview_corridor(
            (590, 980),
            preview,
            None,
            96.0
        ));
        assert!(is_cursor_inside_dock_preview_corridor(
            (590, 900),
            preview,
            None,
            96.0
        ));
    }

    #[test]
    fn icon_column_extended_to_monitor_bottom_keeps_bottom_edge_inside_corridor() {
        let preview = (400, 760, 800, 960);
        // Glyph-only rect stops above the bottom edge; column rect reaches monitor bottom 1080.
        let glyph_only = (560, 1000, 620, 1060);
        let icon_column = (560, 1000, 620, 1080);
        assert_eq!(icon_column.3, 1080);
        assert!(is_cursor_inside_dock_preview_corridor(
            (590, 1079),
            preview,
            Some(icon_column),
            96.0
        ));
        assert!(is_cursor_inside_dock_preview_corridor(
            (590, 1080),
            preview,
            Some(icon_column),
            96.0
        ));
        // Regression: the old glyph-only bottom fell outside the corridor and looped hides.
        assert!(!is_cursor_inside_dock_preview_corridor(
            (590, 1079),
            preview,
            Some(glyph_only),
            96.0
        ));
    }

    #[test]
    fn watchdog_dismisses_after_delay_ignores_synthetic_moves_and_handles_immediate_triggers() {
        let mut wd = PreviewHideWatchdog::new(200, 101);
        // Synthetic stationary WM_MOUSEMOVE duplicate is ignored
        assert!(wd.accept_mouse_move((50, 50)));
        assert!(!wd.accept_mouse_move((50, 50)));
        assert!(wd.accept_mouse_move((52, 50)));

        // Inside corridor never hides and clears countdown
        assert!(!wd.evaluate_tick(1_000, true, false, false, 101));
        assert!(!wd.evaluate_tick(1_050, false, false, false, 101));
        assert!(!wd.evaluate_tick(1_200, false, false, false, 101));
        // Re-entering resets outside countdown
        assert!(!wd.evaluate_tick(1_220, true, false, false, 101));
        assert!(!wd.evaluate_tick(1_250, false, false, false, 101));
        assert!(!wd.evaluate_tick(1_449, false, false, false, 101));
        // Reaches hide_delay_ms (200 ms) -> dismiss!
        assert!(wd.evaluate_tick(1_450, false, false, false, 101));

        // Immediate dismissal triggers: Esc, outside click, foreground change
        wd.reset_for_show(200, 101);
        assert!(wd.evaluate_tick(2_000, true, false, true, 101));
        assert!(wd.evaluate_tick(2_000, false, true, false, 101));
        assert!(!wd.evaluate_tick(2_000, true, true, false, 101));
        assert!(wd.evaluate_tick(2_000, true, false, false, 202));
    }

    #[test]
    fn repeated_schedule_hide_preserves_deadline_without_starvation() {
        let mut wd = PreviewHideWatchdog::new(200, 101);
        wd.outside_since_ms.get_or_insert(5_000);
        // Repeated schedule_hide calls at 240 Hz must preserve the original outside_since_ms.
        for t in (5_004..=5_196).step_by(4) {
            wd.outside_since_ms.get_or_insert(t);
            assert!(!wd.evaluate_tick(t, false, false, false, 101));
        }
        assert_eq!(wd.outside_since_ms, Some(5_000));
        assert!(wd.evaluate_tick(5_200, false, false, false, 101));
    }
}
