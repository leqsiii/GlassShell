use std::cell::Cell;
use windows::core::{s, w};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMSBT_MAINWINDOW, DWMSBT_NONE,
    DWMSBT_TRANSIENTWINDOW, DWMWA_BORDER_COLOR, DWMWA_SYSTEMBACKDROP_TYPE,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND,
    DWM_SYSTEMBACKDROP_TYPE,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateRoundRectRgn, DeleteObject, EndPaint, FillRect, GetStockObject, SetWindowRgn,
    BLACK_BRUSH, HBRUSH, HRGN, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    BeginDeferWindowPos, CreateWindowExW, DefWindowProcW, DeferWindowPos, DestroyWindow,
    EndDeferWindowPos, LoadCursorW, RegisterClassExW, SetWindowPos, ShowWindow, HMENU, IDC_ARROW,
    SET_WINDOW_POS_FLAGS, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SWP_SHOWWINDOW,
    SW_HIDE, WM_ERASEBKGND, WM_PAINT, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackdropStyle {
    None,
    /// Zero-lag DWM Gaussian blur behind window (ideal for 144Hz animated/resized Dock pill).
    BlurBehind,
    /// Rich Windows 10/11 Acrylic blur behind window (ideal for static bars, flyouts, popovers).
    Acrylic,
    Mica,
}

#[repr(C)]
struct AccentPolicy {
    accent_state: u32,
    accent_flags: u32,
    gradient_color: u32,
    animation_id: u32,
}

#[repr(C)]
struct WindowCompositionAttribData {
    attrib: u32,
    pv_data: *mut AccentPolicy,
    cb_data: usize,
}

const WCA_ACCENT_POLICY: u32 = 19;
const ACCENT_DISABLED: u32 = 0;
const ACCENT_ENABLE_BLURBEHIND: u32 = 3;
const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;

type SetWindowCompositionAttributeFn =
    unsafe extern "system" fn(HWND, *mut WindowCompositionAttribData) -> BOOL;

static SET_WCA_FN: std::sync::OnceLock<Option<SetWindowCompositionAttributeFn>> =
    std::sync::OnceLock::new();

static OS_BUILD_NUMBER: std::sync::OnceLock<u32> = std::sync::OnceLock::new();

/// Canonical Windows backdrop capability tier (`ARCHITECTURE.md` §1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OsBackdropTier {
    /// Windows 11 23H2/24H2/25H2/26H2+ (`build >= 22631`): native `RoundedBlurBackdrop`.
    Win11RoundedBlur,
    /// Windows 10 1809+ through Windows 11 22H2 (`17763 <= build < 22631`): clipped glass fallback.
    Win10ClippedGlass,
    /// Unsupported / pre-1809 or unknown build (`< 17763`): solid/basic fallback.
    BasicFallback,
}

/// Pure classifier mapping a real Windows build number onto [`OsBackdropTier`].
#[inline]
pub fn classify_os_backdrop_tier(build: u32) -> OsBackdropTier {
    if build >= 22631 {
        OsBackdropTier::Win11RoundedBlur
    } else if build >= 17763 {
        OsBackdropTier::Win10ClippedGlass
    } else {
        OsBackdropTier::BasicFallback
    }
}

#[repr(C)]
struct RtlOsVersionInfoW {
    dw_os_version_info_size: u32,
    dw_major_version: u32,
    dw_minor_version: u32,
    dw_build_number: u32,
    dw_platform_id: u32,
    sz_csd_version: [u16; 128],
}

type RtlGetVersionFn = unsafe extern "system" fn(*mut RtlOsVersionInfoW) -> i32;

/// Returns the true Windows OS build number via `ntdll!RtlGetVersion` (cached, unaffected by
/// manifest compatibility shims). Returns `0` only if `RtlGetVersion` cannot be queried.
pub fn windows_build_number() -> u32 {
    *OS_BUILD_NUMBER.get_or_init(|| unsafe {
        let Some(ntdll) = GetModuleHandleW(w!("ntdll.dll")).ok() else {
            return 0;
        };
        let Some(proc) = GetProcAddress(ntdll, s!("RtlGetVersion")) else {
            return 0;
        };
        let rtl_get_version: RtlGetVersionFn = std::mem::transmute(proc);
        let mut info = RtlOsVersionInfoW {
            dw_os_version_info_size: std::mem::size_of::<RtlOsVersionInfoW>() as u32,
            dw_major_version: 0,
            dw_minor_version: 0,
            dw_build_number: 0,
            dw_platform_id: 0,
            sz_csd_version: [0u16; 128],
        };
        if rtl_get_version(&mut info) == 0 {
            info.dw_build_number
        } else {
            0
        }
    })
}

/// Returns the active [`OsBackdropTier`] for this Windows host.
pub fn os_backdrop_tier() -> OsBackdropTier {
    classify_os_backdrop_tier(windows_build_number())
}

/// Whether a surface asks for [`RoundedBlurBackdrop`] first. Every surface asks here, so two of them
/// never pick different glass on the same Windows.
pub fn has_native_blur() -> bool {
    os_backdrop_tier() == OsBackdropTier::Win11RoundedBlur
}

/// Returns `true` on Windows 11 (build >= 22000) where `DWMWCP_ROUND` and Mica are supported,
/// and `false` on Windows 10 where rounded backdrop windows require `SetWindowRgn` clipping.
pub fn is_windows_11_or_newer() -> bool {
    let build = windows_build_number();
    build == 0 || build >= 22000
}

/// Returns `true` when `style` should request Windows 11 `DWMWA_SYSTEMBACKDROP_TYPE` (Mica)
/// before falling back to `SetWindowCompositionAttribute` blur.
pub fn backdrop_uses_dwm_mica_first(style: BackdropStyle) -> bool {
    matches!(style, BackdropStyle::Mica)
}

/// Computes `(inset_x_px, inset_y_px, needs_win10_rgn)` for a companion backdrop window.
/// On Windows 11, native `DWMWCP_ROUND` provides antialiased 8-DIP corners so circle-in-circle
/// inset keeps corners strictly inside the D2D capsule without jagged GDI regions.
/// On Windows 10, `DWMWCP_ROUND` is ignored by DWM, so zero extra inset + `SetWindowRgn`
/// rounded clipping eliminates protruding square blur corners.
pub fn compute_backdrop_inset_for_os(radius_px: i32, dpi: f32, is_win11: bool) -> (i32, i32, bool) {
    if is_win11 {
        let (ix, iy) = compute_pill_backdrop_inset(radius_px, dpi);
        (ix, iy, false)
    } else {
        (0, 0, radius_px > 0)
    }
}

/// Atomically repositions/resizes a pair of windows (typically content + companion backdrop)
/// in a single DWM composition frame using `BeginDeferWindowPos` / `DeferWindowPos` / `EndDeferWindowPos`.
///
/// # Safety
/// Both `HWND`s must be valid top-level windows owned by the calling thread.
pub unsafe fn defer_window_pos_pair(
    first: (HWND, HWND, i32, i32, i32, i32, SET_WINDOW_POS_FLAGS),
    second: (HWND, HWND, i32, i32, i32, i32, SET_WINDOW_POS_FLAGS),
) {
    let ok = BeginDeferWindowPos(2)
        .and_then(|hdwp| {
            DeferWindowPos(
                hdwp, first.0, first.1, first.2, first.3, first.4, first.5, first.6,
            )
        })
        .and_then(|hdwp| {
            DeferWindowPos(
                hdwp, second.0, second.1, second.2, second.3, second.4, second.5, second.6,
            )
        })
        .and_then(|hdwp| EndDeferWindowPos(hdwp))
        .is_ok();
    if !ok {
        let _ = SetWindowPos(
            first.0, first.1, first.2, first.3, first.4, first.5, first.6,
        );
        let _ = SetWindowPos(
            second.0, second.1, second.2, second.3, second.4, second.5, second.6,
        );
    }
}

fn try_set_composition_accent(
    hwnd: HWND,
    state: u32,
    accent_flags: u32,
    gradient_color: u32,
) -> bool {
    unsafe {
        let func = *SET_WCA_FN.get_or_init(|| {
            let user32 = GetModuleHandleW(w!("user32.dll")).ok()?;
            let proc = GetProcAddress(user32, s!("SetWindowCompositionAttribute"))?;
            Some(std::mem::transmute::<
                unsafe extern "system" fn() -> isize,
                SetWindowCompositionAttributeFn,
            >(proc))
        });
        let Some(func) = func else {
            return false;
        };
        let mut policy = AccentPolicy {
            accent_state: state,
            accent_flags,
            gradient_color,
            animation_id: 0,
        };
        let mut data = WindowCompositionAttribData {
            attrib: WCA_ACCENT_POLICY,
            pv_data: &mut policy,
            cb_data: std::mem::size_of::<AccentPolicy>(),
        };
        func(hwnd, &mut data).as_bool()
    }
}

/// Applies true always-active Acrylic/Blur backdrop with rounded corners.
pub fn apply_acrylic_backdrop(hwnd: HWND, style: BackdropStyle, dark_mode: bool) {
    apply_backdrop_ex(hwnd, style, dark_mode, true);
}

/// Applies true always-active Acrylic/Blur backdrop (even on `WS_EX_NOACTIVATE` windows where
/// Windows 11 `DWMWA_SYSTEMBACKDROP_TYPE` otherwise falls back to opaque solid grey).
pub fn apply_backdrop_ex(hwnd: HWND, style: BackdropStyle, dark_mode: bool, rounded_corners: bool) {
    unsafe {
        let margins = MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        };
        if let Err(e) = DwmExtendFrameIntoClientArea(hwnd, &margins) {
            log_blur_warning(&format!("DwmExtendFrameIntoClientArea failed: {e}"));
        }

        let dark_val: i32 = if dark_mode { 1 } else { 0 };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark_val as *const _ as *const _,
            std::mem::size_of::<i32>() as u32,
        );

        let corner = if rounded_corners {
            DWMWCP_ROUND
        } else {
            DWMWCP_DONOTROUND
        };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const _ as *const _,
            std::mem::size_of_val(&corner) as u32,
        );

        // Disable Windows 11 automatic 1px DWM window border so custom rounded pill
        // backdrops (Dock / Flyouts) never exhibit a protruding square/grey outer frame.
        const DWMWA_COLOR_NONE: u32 = 0xFFFF_FFFE;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &DWMWA_COLOR_NONE as *const _ as *const _,
            std::mem::size_of::<u32>() as u32,
        );

        // Minimal non-zero alpha tint (AABBGGRR) activates Acrylic blur without hiding the wallpaper;
        // Direct2D overlay surfaces control the actual tint color and glass opacity.
        if backdrop_uses_dwm_mica_first(style) {
            // Disable WCA accent first so it never overrides Win11 DWM Mica.
            let _ = try_set_composition_accent(hwnd, ACCENT_DISABLED, 0, 0);
            let backdrop: DWM_SYSTEMBACKDROP_TYPE = DWMSBT_MAINWINDOW;
            let mica_ok = DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                &backdrop as *const _ as *const _,
                std::mem::size_of_val(&backdrop) as u32,
            )
            .is_ok();
            if !mica_ok && !try_set_composition_accent(hwnd, ACCENT_ENABLE_BLURBEHIND, 0, 0) {
                log_blur_warning("Mica and blur-behind accent both rejected: no backdrop");
            }
            return;
        }

        let (accent_state, accent_flags, gradient_color) = match style {
            BackdropStyle::None => (ACCENT_DISABLED, 0, 0),
            BackdropStyle::BlurBehind | BackdropStyle::Mica => (ACCENT_ENABLE_BLURBEHIND, 0, 0),
            BackdropStyle::Acrylic => {
                let tint = if dark_mode {
                    0x01_14_10_0C
                } else {
                    0x01_F8_F5_F2
                };
                (ACCENT_ENABLE_ACRYLICBLURBEHIND, 2, tint)
            }
        };

        let applied = try_set_composition_accent(hwnd, accent_state, accent_flags, gradient_color);
        if !applied && style != BackdropStyle::None {
            log_blur_warning("accent policy rejected, trying DWM system backdrop");
        }
        if !applied || style == BackdropStyle::None {
            let backdrop: DWM_SYSTEMBACKDROP_TYPE = match style {
                BackdropStyle::None => DWMSBT_NONE,
                BackdropStyle::Acrylic | BackdropStyle::BlurBehind => DWMSBT_TRANSIENTWINDOW,
                BackdropStyle::Mica => DWMSBT_MAINWINDOW,
            };
            if let Err(e) = DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                &backdrop as *const _ as *const _,
                std::mem::size_of_val(&backdrop) as u32,
            ) {
                if style != BackdropStyle::None {
                    log_blur_warning(&format!("DWM system backdrop failed, no blur: {e}"));
                }
            }
        }
    }
}

fn log_blur_warning(msg: &str) {
    glass_core::logging::log_once(glass_core::config::LogLevel::Warn, "blur", msg);
}

/// Computes `(inset_x_px, inset_y_px)` so a Windows 11 `DWMWCP_ROUND` backdrop window
/// (native 8 DIP corner radius) stays strictly inside a Direct2D rounded capsule of
/// corner radius `radius_px` at every angle (0°..90°), keeping vertical inset minimal
/// (1..4 DIP) and computing the exact analytical horizontal inset from circle-in-circle
/// containment.
pub fn compute_pill_backdrop_inset(radius_px: i32, dpi: f32) -> (i32, i32) {
    let scale = (dpi / 96.0).max(1.0);
    let native_r = (8.0 * scale).round() as i32;
    if radius_px <= native_r {
        return (1, 1);
    }
    let delta = (radius_px - native_r) as f32;
    let max_y = (4.0 * scale).ceil().min((delta * 0.5).max(1.0));
    let inset_y_f = (delta * 0.16).ceil().clamp(1.0, max_y);
    let dy_rem = (delta - inset_y_f).max(0.0);
    let max_dx_rem = (delta * delta - dy_rem * dy_rem).max(0.0).sqrt();
    let inset_x = ((delta - max_dx_rem).ceil() as i32 + 1).max(1);
    let inset_y = (inset_y_f as i32).max(1);
    (inset_x, inset_y)
}

/// Expands a GDI `CreateRoundRectRgn` rectangle outward by `margin_px` (clamped `2..=4`) so a
/// 1-bit integer window region never slices through an anti-aliased Direct2D rounded border.
/// Returns `(left, top, right_excl, bottom_excl, ellipse_diam)`.
pub fn compute_aa_window_rgn_rect(
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    radius_px: i32,
    margin_px: i32,
) -> (i32, i32, i32, i32, i32) {
    let m = margin_px.clamp(2, 4);
    let l = left.saturating_sub(m);
    let t = top.saturating_sub(m);
    let r_excl = right.saturating_add(m + 1);
    let b_excl = bottom.saturating_add(m + 1);
    let eff_r = radius_px.saturating_add(m).max(0);
    let min_dim = (r_excl - l).min(b_excl - t).max(2);
    let diam = if eff_r == 0 {
        0
    } else {
        (eff_r * 2 + 1).clamp(2, min_dim)
    };
    (l, t, r_excl, b_excl, diam)
}

/// Computes a safe GDI `CreateRoundRectRgn` ellipse diameter for a window whose Direct2D card
/// fills `(0, 0, width_px, height_px)` flush with the HWND bounds. Shrinking the GDI corner radius
/// slightly ensures the 1-bit corner arc stays `>= 2.5 px` *outside* the anti-aliased D2D curve
/// at 45° corners across 100%–200% DPI (preventing stair-stepped clipped bevels).
pub fn compute_flush_window_aa_rgn_diam(
    width_px: i32,
    height_px: i32,
    radius_px: i32,
    dpi: f32,
) -> i32 {
    if radius_px <= 0 || width_px <= 2 || height_px <= 2 {
        return 0;
    }
    let scale = if dpi.is_finite() {
        (dpi / 96.0).clamp(1.0, 3.0)
    } else {
        1.0
    };
    // At 45°, reducing corner radius by `Δr` pushes the arc outward by `Δr * (√2 - 1) ≈ 0.414 * Δr`.
    // Using `ceil(6.0 * scale)` guarantees `>= 2.5 px` diagonal clearance at 96..192 DPI.
    let shrink = (6.0 * scale).ceil() as i32;
    let safe_r = (radius_px - shrink).max(0);
    if safe_r == 0 {
        return 0;
    }
    (safe_r * 2 + 1).clamp(2, width_px.min(height_px))
}

/// Clips a backdrop window to an exact rounded pill region (inset by 1px inside the
/// antialiased Direct2D capsule boundary so square or stair-stepped GDI corners never
/// protrude behind the Dock at any corner radius).
pub fn apply_rounded_window_region(hwnd: HWND, width_px: i32, height_px: i32, radius_px: i32) {
    if hwnd.0.is_null() || width_px <= 2 || height_px <= 2 {
        return;
    }
    unsafe {
        let inset = 1;
        let inner_w = (width_px - inset * 2).max(2);
        let inner_h = (height_px - inset * 2).max(2);
        let eff_r = (radius_px - inset).max(0);
        let diam = if eff_r <= 0 {
            0
        } else {
            (eff_r * 2 + 1).clamp(2, inner_w.min(inner_h))
        };
        let rgn = CreateRoundRectRgn(
            inset,
            inset,
            width_px - inset + 1,
            height_px - inset + 1,
            diam,
            diam,
        );
        if !rgn.0.is_null() {
            // Once SetWindowRgn succeeds (non-zero), Windows owns `rgn`.
            // Pass `false` for bRedraw to avoid forcing a synchronous GDI repaint mid-animation.
            if SetWindowRgn(hwnd, rgn, false) == 0 {
                let _ = DeleteObject(rgn);
            }
        }
    }
}

/// Clears a GDI-backed backdrop window with transparent black (`BLACK_BRUSH` under DWM extended frame).
pub fn paint_transparent_backdrop(hwnd: HWND) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let hdc = BeginPaint(hwnd, &mut ps);
        if !hdc.0.is_null() {
            let brush = HBRUSH(GetStockObject(BLACK_BRUSH).0);
            let _ = FillRect(hdc, &ps.rcPaint, brush);
        }
        let _ = EndPaint(hwnd, &ps);
    }
}

thread_local! {
    static BACKDROP_CLASS_REG: Cell<bool> = const { Cell::new(false) };
}

unsafe extern "system" fn floating_backdrop_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        match msg {
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => {
                paint_transparent_backdrop(hwnd);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

/// Companion GDI backdrop window that provides crisp hardware DWM blur clipped to Windows 11
/// native rounded corners (`DWMWCP_ROUND`) or Windows 10 rounded regions (`SetWindowRgn`)
/// behind a `WS_EX_NOREDIRECTIONBITMAP` DirectComposition surface — eliminating square corner bleed.
pub struct GlassBackdropWindow {
    pub hwnd: HWND,
    inset_x_px: Cell<i32>,
    inset_y_px: Cell<i32>,
    blur_enabled: Cell<bool>,
    backdrop_applied: Cell<bool>,
    dark_mode: Cell<bool>,
    last_rgn_key: Cell<(i32, i32, i32)>,
}

impl GlassBackdropWindow {
    pub fn new(dark_mode: bool) -> Option<Self> {
        Self::new_with_blur(dark_mode, true)
    }

    pub fn new_with_blur(dark_mode: bool, blur_enabled: bool) -> Option<Self> {
        unsafe {
            let hinstance = GetModuleHandleW(None).ok()?;
            BACKDROP_CLASS_REG.with(|reg| {
                if !reg.get() {
                    let wc = WNDCLASSEXW {
                        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                        lpfnWndProc: Some(floating_backdrop_wnd_proc),
                        hInstance: hinstance.into(),
                        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                        lpszClassName: w!("GlassShellFloatingBackdrop"),
                        ..Default::default()
                    };
                    RegisterClassExW(&wc);
                    reg.set(true);
                }
            });
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOPMOST,
                w!("GlassShellFloatingBackdrop"),
                w!(""),
                WS_POPUP,
                0,
                0,
                16,
                16,
                HWND::default(),
                HMENU::default(),
                hinstance,
                None,
            )
            .map_err(|e| log_blur_warning(&format!("companion backdrop window failed: {e}")))
            .ok()?;
            glass_core::logging::log_once(
                glass_core::config::LogLevel::Info,
                "blur",
                &format!("companion window backdrop (no WinRT blur): blur_enabled={blur_enabled}"),
            );
            apply_backdrop_ex(
                hwnd,
                if blur_enabled {
                    BackdropStyle::BlurBehind
                } else {
                    BackdropStyle::None
                },
                dark_mode,
                true,
            );
            Some(Self {
                hwnd,
                inset_x_px: Cell::new(1),
                inset_y_px: Cell::new(1),
                blur_enabled: Cell::new(blur_enabled),
                backdrop_applied: Cell::new(blur_enabled),
                dark_mode: Cell::new(dark_mode),
                last_rgn_key: Cell::new((0, 0, 0)),
            })
        }
    }

    pub fn is_blur_enabled(&self) -> bool {
        self.blur_enabled.get()
    }

    fn ensure_backdrop_applied(&self) {
        if self.blur_enabled.get() && !self.backdrop_applied.get() {
            apply_backdrop_ex(
                self.hwnd,
                BackdropStyle::BlurBehind,
                self.dark_mode.get(),
                true,
            );
            self.backdrop_applied.set(true);
        }
    }

    pub fn set_dark_mode(&self, dark_mode: bool) {
        self.dark_mode.set(dark_mode);
        if self.backdrop_applied.get() {
            let style = if self.blur_enabled.get() {
                BackdropStyle::BlurBehind
            } else {
                BackdropStyle::None
            };
            apply_backdrop_ex(self.hwnd, style, dark_mode, true);
        }
    }

    /// Toggles DWM blur behind the backdrop window without destroying the companion HWND.
    pub fn set_blur_enabled(&self, enabled: bool, dark_mode: bool) {
        self.blur_enabled.set(enabled);
        self.dark_mode.set(dark_mode);
        let style = if enabled {
            BackdropStyle::BlurBehind
        } else {
            BackdropStyle::None
        };
        apply_backdrop_ex(self.hwnd, style, dark_mode, true);
        self.backdrop_applied.set(enabled);
        if !enabled {
            self.hide();
        }
    }

    fn prepare_rounded_rect(
        &self,
        content_hwnd: HWND,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        radius_px: i32,
    ) -> (i32, i32, i32, i32) {
        self.ensure_backdrop_applied();
        let dpi = unsafe { (GetDpiForWindow(content_hwnd) as f32).max(96.0) };
        let (inset_x, inset_y, needs_win10_rgn) =
            compute_backdrop_inset_for_os(radius_px, dpi, is_windows_11_or_newer());
        self.inset_x_px.set(inset_x);
        self.inset_y_px.set(inset_y);
        let bx = x + inset_x;
        let by = y + inset_y;
        let bw = (w - inset_x * 2).max(2);
        let bh = (h - inset_y * 2).max(2);
        if needs_win10_rgn {
            let key = (bw, bh, radius_px);
            if self.last_rgn_key.get() != key {
                self.last_rgn_key.set(key);
                apply_rounded_window_region(self.hwnd, bw, bh, radius_px);
            }
        }
        (bx, by, bw, bh)
    }

    pub fn sync_rounded(&self, content_hwnd: HWND, x: i32, y: i32, w: i32, h: i32, radius_px: i32) {
        if !self.blur_enabled.get() {
            self.hide();
            return;
        }
        let (bx, by, bw, bh) = self.prepare_rounded_rect(content_hwnd, x, y, w, h, radius_px);
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                content_hwnd,
                bx,
                by,
                bw,
                bh,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }

    /// Atomically positions/shows `content_hwnd` and this companion backdrop in a single DWM frame.
    /// Respects `blur_enabled = false` (hides backdrop and moves only `content_hwnd`).
    #[allow(clippy::too_many_arguments)]
    pub fn sync_pair_rounded(
        &self,
        content_hwnd: HWND,
        insert_after: HWND,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        radius_px: i32,
        content_flags: SET_WINDOW_POS_FLAGS,
        show_backdrop: bool,
    ) {
        if !self.blur_enabled.get() || !show_backdrop {
            self.hide();
            unsafe {
                let _ = SetWindowPos(content_hwnd, insert_after, x, y, w, h, content_flags);
            }
            return;
        }
        let (bx, by, bw, bh) = self.prepare_rounded_rect(content_hwnd, x, y, w, h, radius_px);
        unsafe {
            defer_window_pos_pair(
                (content_hwnd, insert_after, x, y, w, h, content_flags),
                (
                    self.hwnd,
                    content_hwnd,
                    bx,
                    by,
                    bw,
                    bh,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                ),
            );
        }
    }

    /// Atomically moves `content_hwnd` and this companion backdrop together (e.g. during open/close
    /// slide or shake animations) with zero 1-frame lag.
    #[allow(clippy::too_many_arguments)]
    pub fn move_pair_behind(
        &self,
        content_hwnd: HWND,
        insert_after: HWND,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        content_flags: SET_WINDOW_POS_FLAGS,
    ) {
        if !self.blur_enabled.get() {
            unsafe {
                let _ = SetWindowPos(content_hwnd, insert_after, x, y, w, h, content_flags);
            }
            return;
        }
        self.ensure_backdrop_applied();
        let ix = self.inset_x_px.get();
        let iy = self.inset_y_px.get();
        let bx = x + ix;
        let by = y + iy;
        let bw = (w - ix * 2).max(2);
        let bh = (h - iy * 2).max(2);
        unsafe {
            defer_window_pos_pair(
                (content_hwnd, insert_after, x, y, w, h, content_flags),
                (self.hwnd, content_hwnd, bx, by, bw, bh, SWP_NOACTIVATE),
            );
        }
    }

    /// Assigns ownership of `rgn` to this backdrop window (if non-null) and places it directly
    /// behind `content_hwnd`.
    pub fn sync_region(&self, content_hwnd: HWND, x: i32, y: i32, w: i32, h: i32, rgn: HRGN) {
        if !self.blur_enabled.get() {
            if !rgn.is_invalid() {
                unsafe {
                    let _ = DeleteObject(rgn);
                }
            }
            self.hide();
            return;
        }
        self.ensure_backdrop_applied();
        self.inset_x_px.set(0);
        self.inset_y_px.set(0);
        unsafe {
            if !rgn.is_invalid() && SetWindowRgn(self.hwnd, rgn, false) == 0 {
                let _ = DeleteObject(rgn);
            }
            let _ = SetWindowPos(
                self.hwnd,
                content_hwnd,
                x,
                y,
                w,
                h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }

    pub fn move_behind(&self, content_hwnd: HWND, x: i32, y: i32, w: i32, h: i32) {
        if !self.blur_enabled.get() {
            self.hide();
            return;
        }
        self.ensure_backdrop_applied();
        let ix = self.inset_x_px.get();
        let iy = self.inset_y_px.get();
        let bx = x + ix;
        let by = y + iy;
        let bw = (w - ix * 2).max(2);
        let bh = (h - iy * 2).max(2);
        unsafe {
            let _ = SetWindowPos(self.hwnd, content_hwnd, bx, by, bw, bh, SWP_NOACTIVATE);
        }
    }

    pub fn hide(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        if self.backdrop_applied.replace(false) {
            apply_backdrop_ex(self.hwnd, BackdropStyle::None, self.dark_mode.get(), false);
            self.last_rgn_key.set((0, 0, 0));
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND::default(),
                    0,
                    0,
                    1,
                    1,
                    SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_HIDEWINDOW,
                );
            }
        }
    }
}

impl Drop for GlassBackdropWindow {
    fn drop(&mut self) {
        if !self.hwnd.0.is_null() {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        backdrop_uses_dwm_mica_first, classify_os_backdrop_tier, compute_aa_window_rgn_rect,
        compute_backdrop_inset_for_os, compute_flush_window_aa_rgn_diam,
        compute_pill_backdrop_inset, BackdropStyle, OsBackdropTier,
    };

    #[test]
    fn mica_backdrop_prefers_dwm_system_backdrop_first() {
        assert!(backdrop_uses_dwm_mica_first(BackdropStyle::Mica));
        assert!(!backdrop_uses_dwm_mica_first(BackdropStyle::Acrylic));
        assert!(!backdrop_uses_dwm_mica_first(BackdropStyle::BlurBehind));
        assert!(!backdrop_uses_dwm_mica_first(BackdropStyle::None));
    }

    #[test]
    fn win10_uses_rounded_region_while_win11_uses_native_dwm_inset() {
        let (ix11, iy11, rgn11) = compute_backdrop_inset_for_os(18, 96.0, true);
        assert!(!rgn11);
        assert!(ix11 >= 1 && iy11 >= 1);

        let (ix10, iy10, rgn10) = compute_backdrop_inset_for_os(18, 96.0, false);
        assert!(rgn10);
        assert_eq!((ix10, iy10), (0, 0));

        let (_, _, rgn10_square) = compute_backdrop_inset_for_os(0, 96.0, false);
        assert!(!rgn10_square);
    }

    #[test]
    fn pill_backdrop_inset_keeps_dwm_corner_strictly_inside_capsule() {
        for dpi in [96.0_f32, 120.0, 144.0, 192.0] {
            let scale = (dpi / 96.0).max(1.0);
            let native_r = (8.0 * scale).round() as i32;
            for radius_px in 0..=64 {
                let (ix, iy) = compute_pill_backdrop_inset(radius_px, dpi);
                assert!(ix >= 1 && iy >= 1);
                if radius_px > native_r {
                    let cx_in = (ix + native_r) as f32;
                    let cy_in = (iy + native_r) as f32;
                    let c_out = radius_px as f32;
                    let dx = (cx_in - c_out).abs();
                    let dy = (cy_in - c_out).abs();
                    let reach = (dx * dx + dy * dy).sqrt() + native_r as f32;
                    assert!(
                        reach <= radius_px as f32 + 1e-4,
                        "corner poked out at dpi={dpi}, radius_px={radius_px}: inset=({ix},{iy}), reach={reach}"
                    );
                }
            }
        }
    }

    #[test]
    fn os_backdrop_tier_classifies_win11_win10_and_fallback_builds() {
        assert_eq!(classify_os_backdrop_tier(0), OsBackdropTier::BasicFallback);
        assert_eq!(
            classify_os_backdrop_tier(17762),
            OsBackdropTier::BasicFallback
        );
        assert_eq!(
            classify_os_backdrop_tier(17763),
            OsBackdropTier::Win10ClippedGlass
        );
        assert_eq!(
            classify_os_backdrop_tier(19045),
            OsBackdropTier::Win10ClippedGlass
        );
        assert_eq!(
            classify_os_backdrop_tier(22621),
            OsBackdropTier::Win10ClippedGlass
        );
        assert_eq!(
            classify_os_backdrop_tier(22631),
            OsBackdropTier::Win11RoundedBlur
        );
        assert_eq!(
            classify_os_backdrop_tier(26100),
            OsBackdropTier::Win11RoundedBlur
        );
    }

    #[test]
    fn aa_window_rgn_margin_keeps_gdi_clip_outside_aa_curve() {
        for margin in [1, 2, 3, 4, 8] {
            let (l, t, r_excl, b_excl, diam) =
                compute_aa_window_rgn_rect(10, 20, 210, 120, 24, margin);
            let m = margin.clamp(2, 4);
            assert!(10 - l >= 2 && t <= 18);
            assert_eq!(l, 10 - m);
            assert_eq!(t, 20 - m);
            assert_eq!(r_excl, 210 + m + 1);
            assert_eq!(b_excl, 120 + m + 1);
            assert_eq!(diam, (24 + m) * 2 + 1);
        }

        // Verify 45° diagonal clearance for flush-bounded rounded windows across 100%-200% DPI.
        for dpi in [96.0_f32, 120.0, 144.0, 192.0] {
            let scale = dpi / 96.0;
            let radius_px = (22.0 * scale).round() as i32;
            let w_px = (240.0 * scale).round() as i32;
            let h_px = (140.0 * scale).round() as i32;
            let diam = compute_flush_window_aa_rgn_diam(w_px, h_px, radius_px, dpi);
            let safe_r = (diam / 2) as f32;
            let clearance_diag = (radius_px as f32 - safe_r) * (std::f32::consts::SQRT_2 - 1.0);
            assert!(
                clearance_diag >= 2.0,
                "diagonal clearance too small at dpi={dpi}: safe_r={safe_r}, radius={radius_px}, diag={clearance_diag}"
            );
        }
    }
}
