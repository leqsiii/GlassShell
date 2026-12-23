//! Optional macOS-style Quick Look (`Space` on a selected file in File Explorer or Desktop)
//! with Liquid Glass preview (WIC/D2D images, <= 512 KB UTF-8 text/code) and offline
//! `Windows.Media.Ocr` ("Copy Text (OCR)").
//!
//! Safety & zero-idle invariants:
//! - `0%` CPU, `0` threads, and `0` keyboard hooks while disabled.
//! - `WH_KEYBOARD_LL` NEVER calls UIA, COM, or filesystem APIs synchronously; it only filters
//!   `VK_SPACE` on `CabinetWClass`/`Progman`/`WorkerW` and posts `WM_APP_QUICK_LOOK_SPACE`.
//! - UIA focus checks (ignoring text/edit boxes), `IShellWindows` lookup, WIC decoding, text
//!   reads (`<= 512 KB`), and `Windows.Media.Ocr` all run on bounded background workers
//!   (`MAX_CONCURRENT_PREVIEWS = 2`).
//! - Closing the preview drops `GfxSurface` and pixel buffers and calls `glass_gfx::trim_gpu_memory()`.

use crate::input_hooks;
use crate::window_tools::copy_text_to_clipboard;
use glass_core::{
    concentric_radius, Spring, SpringConfig, SurfaceRole, ThemeConfig, UiLang, R_WINDOW,
};
use glass_gfx::{
    clamp_popup_rect_in_work_area, color_from_rgba, color_with_alpha, dpi_from_wm_dpichanged,
    draw_button, draw_specular_rim, draw_traffic_lights, force_foreground_window,
    monitor_from_window, morph_spring, os_backdrop_tier, ButtonVariant, ControlState, DesignTokens,
    FontWeight, GfxSurface, GlassBackdropWindow, IconBitmap, OsBackdropTier, PopupAlignX,
    PopupAlignY, RoundedBlurBackdrop, TextAlign, TrafficLightKind, HAIRLINE_DARK, HAIRLINE_LIGHT,
};
use glass_win_shell::{
    decode_image_file_bgra_bounded, is_safe_local_preview_path, is_supported_image_extension,
    recognize_text_from_bgra, ComApartmentGuard, OcrError,
};
use std::cell::RefCell;
use std::fs::File;
use std::io::Read;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;
use windows::core::{w, Interface, VARIANT};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;
use windows::Win32::System::Com::{
    CoCreateInstance, CoTaskMemFree, IServiceProvider, CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, UIA_ComboBoxControlTypeId, UIA_DataItemControlTypeId,
    UIA_DocumentControlTypeId, UIA_EditControlTypeId, UIA_ListItemControlTypeId,
    UIA_TreeItemControlTypeId,
};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_CONTROL, VK_DOWN, VK_ESCAPE,
    VK_LWIN, VK_MENU, VK_NEXT, VK_PRIOR, VK_RWIN, VK_SHIFT, VK_SPACE, VK_UP,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_PublicDesktop, IFolderView, IShellBrowser, IShellItemArray,
    IShellWindows, IWebBrowserApp, SHGetKnownFolderPath, SID_STopLevelBrowser, ShellWindows,
    KF_FLAG_DEFAULT, SIGDN_FILESYSPATH, SVGIO_SELECTION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow, FindWindowExW, GetClassNameW,
    GetForegroundWindow, IsWindow, LoadCursorW, PostMessageW, RegisterClassExW, SetWindowPos,
    ShowWindow, HHOOK, HMENU, HWND_TOPMOST, IDC_ARROW, KBDLLHOOKSTRUCT, LLKHF_INJECTED,
    SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, SW_SHOW, WM_ACTIVATE, WM_APP, WM_CLOSE, WM_DESTROY,
    WM_DPICHANGED, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_SYSKEYDOWN, WM_SYSKEYUP, WNDCLASSEXW, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

/// Posted asynchronously from `WH_KEYBOARD_LL` when Space is pressed in Explorer/Desktop.
/// Distinct from `WM_APP_NOTIF_BRIDGE_UPDATE` (`WM_APP + 245`) so Quick Look never collides.
pub const WM_APP_QUICK_LOOK_SPACE: u32 = WM_APP + 250;
/// Posted asynchronously from background preview loader when a preview payload is ready.
pub const WM_APP_QUICK_LOOK_READY: u32 = WM_APP + 251;
const WM_APP_QL_OCR_DONE: u32 = WM_APP + 252;

/// Hard concurrency ceiling for background Quick Look decoding/OCR workers.
pub const MAX_CONCURRENT_PREVIEWS: usize = 2;
/// Hard cap for UTF-8 text/code file preview reads (`512 KB`).
pub const MAX_TEXT_PREVIEW_BYTES: usize = 512 * 1024;
const PREVIEW_IMAGE_MAX_EDGE: u32 = 1280;

static QL_ENABLED: AtomicBool = AtomicBool::new(false);
static QL_NOTIFY_HWND: AtomicIsize = AtomicIsize::new(0);
static QL_WINDOW_HWND: AtomicIsize = AtomicIsize::new(0);
static QL_WINDOW_OPEN: AtomicBool = AtomicBool::new(false);
static QL_SPACE_DOWN: AtomicBool = AtomicBool::new(false);
static ACTIVE_PREVIEW_JOBS: AtomicUsize = AtomicUsize::new(0);
static PREVIEW_GEN: AtomicU64 = AtomicU64::new(0);

static PENDING_PREVIEW: Mutex<Option<LoadedPreview>> = Mutex::new(None);
static PENDING_OCR: Mutex<Option<(u64, Result<String, OcrError>)>> = Mutex::new(None);

thread_local! {
    static QL_REG: RefCell<bool> = const { RefCell::new(false) };
    static QL_WINDOW: RefCell<Option<QuickLookWindow>> = const { RefCell::new(None) };
}

/// `true` while the preview still grows out of the file it was opened from.
pub(crate) fn is_quick_look_morphing() -> bool {
    QL_WINDOW.with(|cell| {
        cell.try_borrow()
            .map(|g| g.as_ref().is_some_and(|w| w.morphing))
            .unwrap_or(false)
    })
}

/// Advances that growth by one display frame.
pub(crate) fn step_quick_look_frame() -> bool {
    QL_WINDOW.with(|cell| {
        let Ok(mut g) = cell.try_borrow_mut() else {
            return false;
        };
        let Some(w) = g.as_mut().filter(|w| w.morphing) else {
            return false;
        };
        w.step_morph();
        w.morphing
    })
}

struct PreviewSlotGuard;

impl PreviewSlotGuard {
    fn try_acquire() -> Option<Self> {
        let mut cur = ACTIVE_PREVIEW_JOBS.load(Ordering::Acquire);
        loop {
            if cur >= MAX_CONCURRENT_PREVIEWS {
                return None;
            }
            match ACTIVE_PREVIEW_JOBS.compare_exchange_weak(
                cur,
                cur + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return Some(Self),
                Err(next) => cur = next,
            }
        }
    }
}

impl Drop for PreviewSlotGuard {
    fn drop(&mut self) {
        ACTIVE_PREVIEW_JOBS.fetch_sub(1, Ordering::AcqRel);
    }
}

enum PreviewContent {
    Image {
        width: u32,
        height: u32,
        bgra: Vec<u8>,
    },
    Text {
        text: String,
    },
    Metadata,
}

struct LoadedPreview {
    gen: u64,
    anchor_hwnd: isize,
    file_name: String,
    size_bytes: u64,
    content: PreviewContent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OcrUiStatus {
    Idle,
    Running,
    Copied,
    Empty,
}

struct CachedQuickLookFonts {
    gfx_gen: u64,
    ts_q: u16,
    rtl: bool,
    title: IDWriteTextFormat,
    meta: IDWriteTextFormat,
    body: IDWriteTextFormat,
    btn: IDWriteTextFormat,
}

struct QuickLookWindow {
    hwnd: HWND,
    comp_blur: Option<RoundedBlurBackdrop>,
    backdrop: Option<GlassBackdropWindow>,
    surface: Option<GfxSurface>,
    cached_fonts: Option<CachedQuickLookFonts>,
    dpi: f32,
    width: f32,
    height: f32,
    x_px: i32,
    y_px: i32,
    w_px: i32,
    h_px: i32,
    morph_x: Spring,
    morph_y: Spring,
    morph_w: Spring,
    morph_h: Spring,
    morph_last: Option<std::time::Instant>,
    morphing: bool,
    window_focused: bool,
    tokens: DesignTokens,
    lang: UiLang,
    gen: u64,
    file_name: String,
    size_bytes: u64,
    content: Option<PreviewContent>,
    bitmap: Option<IconBitmap>,
    text_scroll_px: f32,
    text_layout_h: f32,
    ocr_btn_w: f32,
    ocr_status: OcrUiStatus,
    hover_close: bool,
    hover_ocr: bool,
    pressed_ocr: bool,
    tracking_mouse: bool,
    visible: bool,
}

/// Pure UIA focus filter: allows file list items and strictly rejects text input fields.
pub fn is_allowed_explorer_focus_control(control_type_id: i32) -> bool {
    if control_type_id == UIA_EditControlTypeId.0
        || control_type_id == UIA_DocumentControlTypeId.0
        || control_type_id == UIA_ComboBoxControlTypeId.0
    {
        return false;
    }
    control_type_id == UIA_ListItemControlTypeId.0
        || control_type_id == UIA_DataItemControlTypeId.0
        || control_type_id == UIA_TreeItemControlTypeId.0
}

/// Decodes a local `file:///C:/...` Shell `LocationURL` into a safe local [`PathBuf`].
pub fn file_url_to_local_path(url: &str) -> Option<PathBuf> {
    let trimmed = url.trim();
    let rest = trimmed
        .strip_prefix("file:///")
        .or_else(|| trimmed.strip_prefix("FILE:///"))?;
    let bytes = rest.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let h1 = (bytes[i + 1] as char).to_digit(16);
            let h2 = (bytes[i + 2] as char).to_digit(16);
            if let (Some(a), Some(b)) = (h1, h2) {
                decoded.push(((a << 4) | b) as u8);
                i += 3;
                continue;
            }
        }
        decoded.push(bytes[i]);
        i += 1;
    }
    let s = String::from_utf8(decoded).ok()?.replace('/', "\\");
    let p = PathBuf::from(&s);
    if is_safe_local_preview_path(&p) {
        Some(p)
    } else {
        None
    }
}

fn resolve_item_in_dir(dir: &Path, focused_name: &str) -> Option<PathBuf> {
    let name = focused_name.trim();
    if name.is_empty() || name.contains('\\') || name.contains('/') || name == "." || name == ".." {
        return None;
    }
    let exact = dir.join(name);
    if is_safe_local_preview_path(&exact) && exact.is_file() {
        return Some(exact);
    }
    // Explorer often hides known file extensions in UIA item names; match unique stem safely.
    let rd = std::fs::read_dir(dir).ok()?;
    for entry in rd.flatten() {
        let p = entry.path();
        if !p.is_file() || !is_safe_local_preview_path(&p) {
            continue;
        }
        if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
            if stem.eq_ignore_ascii_case(name) {
                return Some(p);
            }
        }
    }
    None
}

/// Reads up to `MAX_TEXT_PREVIEW_BYTES` (512 KB) of UTF-8 text/code from a local file,
/// rejecting binary files containing NUL bytes.
pub fn load_text_preview_bounded(path: &Path) -> Option<(String, bool)> {
    if !is_safe_local_preview_path(path) || !path.is_file() {
        return None;
    }
    let file = File::open(path).ok()?;
    let mut buf = Vec::with_capacity(8192);
    file.take((MAX_TEXT_PREVIEW_BYTES + 1) as u64)
        .read_to_end(&mut buf)
        .ok()?;
    let truncated = buf.len() > MAX_TEXT_PREVIEW_BYTES;
    if truncated {
        buf.truncate(MAX_TEXT_PREVIEW_BYTES);
    }
    let probe_len = buf.len().min(4096);
    if buf[..probe_len].contains(&0u8) {
        return None;
    }
    // Strip UTF-8 BOM if present and normalize CRLF for clean DirectWrite rendering.
    let raw_slice = buf.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&buf);
    let text = match std::str::from_utf8(raw_slice) {
        Ok(s) => s.replace("\r\n", "\n"),
        Err(_) => String::from_utf8_lossy(raw_slice).replace("\r\n", "\n"),
    };
    Some((text, truncated))
}

fn format_file_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

fn window_class_local(hwnd: HWND) -> String {
    if hwnd.0.is_null() {
        return String::new();
    }
    // SAFETY: Stack-allocated UTF-16 buffer for local `GetClassNameW` call (< 5 us).
    unsafe {
        let mut buf = [0u16; 96];
        let n = GetClassNameW(hwnd, &mut buf);
        if n <= 0 {
            String::new()
        } else {
            String::from_utf16_lossy(&buf[..n as usize])
        }
    }
}

fn any_modifier_down() -> bool {
    // SAFETY: Pure USER32 async key-state bit reads.
    unsafe {
        let down = |vk: u16| (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0;
        down(VK_CONTROL.0)
            || down(VK_SHIFT.0)
            || down(VK_MENU.0)
            || down(VK_LWIN.0)
            || down(VK_RWIN.0)
    }
}

/// Low-level keyboard hook installed ONLY while Quick Look is enabled.
/// Strictly sub-millisecond: NEVER invokes UIA, COM, or filesystem APIs synchronously.
unsafe extern "system" fn quick_look_keyboard_proc(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    catch_unwind(AssertUnwindSafe(|| unsafe {
        if code >= 0 && lparam.0 != 0 && QL_ENABLED.load(Ordering::Acquire) {
            let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
            let injected = (kb.flags.0 & LLKHF_INJECTED.0) != 0;
            if !injected && kb.vkCode == VK_SPACE.0 as u32 {
                let msg = wparam.0 as u32;
                if msg == WM_KEYUP || msg == WM_SYSKEYUP {
                    QL_SPACE_DOWN.store(false, Ordering::Release);
                } else if (msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN)
                    && !QL_SPACE_DOWN.swap(true, Ordering::AcqRel)
                {
                    if QL_WINDOW_OPEN.load(Ordering::Acquire) {
                        let qh = QL_WINDOW_HWND.load(Ordering::Acquire);
                        if qh != 0 {
                            let _ =
                                PostMessageW(HWND(qh as *mut _), WM_CLOSE, WPARAM(0), LPARAM(0));
                            return LRESULT(1);
                        }
                    } else if !any_modifier_down() {
                        let fg = GetForegroundWindow();
                        let cls = window_class_local(fg);
                        if matches!(cls.as_str(), "CabinetWClass" | "Progman" | "WorkerW") {
                            let notify = QL_NOTIFY_HWND.load(Ordering::Acquire);
                            if notify != 0 {
                                let _ = PostMessageW(
                                    HWND(notify as *mut _),
                                    WM_APP_QUICK_LOOK_SPACE,
                                    WPARAM(fg.0 as usize),
                                    LPARAM(0),
                                );
                            }
                        }
                    }
                }
            }
        }
        CallNextHookEx(HHOOK::default(), code, wparam, lparam)
    }))
    .unwrap_or_else(|_| unsafe { CallNextHookEx(HHOOK::default(), code, wparam, lparam) })
}

/// Enables or completely disables the Quick Look keyboard hook (`0%` overhead when OFF).
pub fn set_quick_look_enabled(enabled: bool, notify_hwnd: HWND) {
    let was_enabled = QL_ENABLED.swap(enabled, Ordering::AcqRel);
    QL_NOTIFY_HWND.store(
        if enabled { notify_hwnd.0 as isize } else { 0 },
        Ordering::Release,
    );
    input_hooks::set(
        input_hooks::Slot::QuickLook,
        enabled.then_some(quick_look_keyboard_proc as input_hooks::HookProc),
    );
    if !enabled && was_enabled {
        QL_SPACE_DOWN.store(false, Ordering::Release);
        close_quick_look();
    }
}

struct CoTaskMemPtrGuard(*mut core::ffi::c_void);
impl Drop for CoTaskMemPtrGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Releases COM task memory returned by `SHGetKnownFolderPath` / `GetDisplayName`.
            unsafe {
                CoTaskMemFree(Some(self.0));
            }
        }
    }
}

fn known_desktop_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    // SAFETY: Queries Windows known desktop paths (supports OneDrive Known Folder Backup).
    unsafe {
        for folder_id in [&FOLDERID_Desktop, &FOLDERID_PublicDesktop] {
            if let Ok(pwstr) = SHGetKnownFolderPath(folder_id, KF_FLAG_DEFAULT, None) {
                let _guard = CoTaskMemPtrGuard(pwstr.0 as *mut _);
                if let Ok(s) = pwstr.to_string() {
                    let p = PathBuf::from(s);
                    if !p.as_os_str().is_empty() && !dirs.contains(&p) {
                        dirs.push(p);
                    }
                }
            }
        }
    }
    if dirs.is_empty() {
        for var in ["USERPROFILE", "PUBLIC"] {
            if let Ok(base) = std::env::var(var) {
                dirs.push(PathBuf::from(base).join("Desktop"));
            }
        }
    }
    dirs
}

fn selected_path_from_folder_view(wb: &IWebBrowserApp, active_tab_hwnd: HWND) -> Option<PathBuf> {
    // SAFETY: Queries the active ShellView selection directly from Explorer's `IShellBrowser`
    // (works across Windows 11 22H2–25H2 Tabs, Recent, Search results, and hidden extensions).
    unsafe {
        let sp: IServiceProvider = wb.cast().ok()?;
        let sb: IShellBrowser = sp.QueryService(&SID_STopLevelBrowser).ok()?;
        let view = sb.QueryActiveShellView().ok()?;
        if !active_tab_hwnd.0.is_null() {
            if let Ok(view_hwnd) = view.GetWindow() {
                if !view_hwnd.0.is_null()
                    && view_hwnd != active_tab_hwnd
                    && !windows::Win32::UI::WindowsAndMessaging::IsChild(active_tab_hwnd, view_hwnd)
                        .as_bool()
                {
                    return None;
                }
            }
        }
        let fv: IFolderView = view.cast().ok()?;
        let items: IShellItemArray = fv.Items(SVGIO_SELECTION).ok()?;
        let count = items.GetCount().ok()?;
        if count == 0 {
            return None;
        }
        let item = items.GetItemAt(0).ok()?;
        let pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let _guard = CoTaskMemPtrGuard(pwstr.0 as *mut _);
        let p = PathBuf::from(pwstr.to_string().ok()?);
        if is_safe_local_preview_path(&p) && p.is_file() {
            Some(p)
        } else {
            None
        }
    }
}

fn resolve_selected_explorer_file_bg(fg_raw: isize) -> Option<PathBuf> {
    let _com = ComApartmentGuard::init_sta().ok()?;
    let fg = HWND(fg_raw as *mut _);
    let cls = window_class_local(fg);
    if !matches!(cls.as_str(), "CabinetWClass" | "Progman" | "WorkerW") {
        return None;
    }

    // SAFETY: STA COM apartment initialized via `_com`; UIA queries read focused item only.
    let (focused_ct, focused_name) = unsafe {
        let uia: IUIAutomation =
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        let el = uia.GetFocusedElement().ok()?;
        let ct = el.CurrentControlType().ok()?.0;
        if ct == UIA_EditControlTypeId.0
            || ct == UIA_DocumentControlTypeId.0
            || ct == UIA_ComboBoxControlTypeId.0
        {
            return None;
        }
        let name = el.CurrentName().map(|s| s.to_string()).unwrap_or_default();
        (ct, name)
    };

    if cls == "Progman" || cls == "WorkerW" {
        if !is_allowed_explorer_focus_control(focused_ct) || focused_name.trim().is_empty() {
            return None;
        }
        for desktop in known_desktop_dirs() {
            if let Some(found) = resolve_item_in_dir(&desktop, &focused_name) {
                return Some(found);
            }
        }
        return None;
    }

    // File Explorer (`CabinetWClass`, including Windows 11 22H2–25H2 Tabs).
    // SAFETY: STA COM apartment active; all COM pointers are RAII-managed.
    unsafe {
        let active_tab = FindWindowExW(
            fg,
            HWND::default(),
            w!("ShellTabWindowClass"),
            windows::core::PCWSTR::null(),
        )
        .unwrap_or_default();
        let sw: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER).ok()?;
        let count = sw.Count().unwrap_or(0).clamp(0, 64);
        for i in 0..count {
            let Ok(disp) = sw.Item(&VARIANT::from(i)) else {
                continue;
            };
            let Ok(wb) = disp.cast::<IWebBrowserApp>() else {
                continue;
            };
            let Ok(wb_hwnd) = wb.HWND() else {
                continue;
            };
            if wb_hwnd.0 != fg_raw {
                continue;
            }
            if let Some(exact) = selected_path_from_folder_view(&wb, active_tab) {
                return Some(exact);
            }
            if is_allowed_explorer_focus_control(focused_ct) && !focused_name.trim().is_empty() {
                if let Ok(url) = wb.LocationURL() {
                    if let Some(folder) = file_url_to_local_path(&url.to_string()) {
                        if let Some(found) = resolve_item_in_dir(&folder, &focused_name) {
                            return Some(found);
                        }
                    }
                }
            }
        }
    }
    None
}

fn load_preview_for_path(path: &Path, anchor_hwnd: isize, gen: u64) -> Option<LoadedPreview> {
    if !is_safe_local_preview_path(path) || !path.is_file() {
        return None;
    }
    let meta = std::fs::symlink_metadata(path).ok()?;
    if meta.file_type().is_symlink() {
        return None;
    }
    let size_bytes = meta.len();
    let raw_name = path.file_name().and_then(|s| s.to_str()).unwrap_or("File");
    let file_name = sanitize_single_line_name(raw_name);

    let content = if is_supported_image_extension(path) {
        if let Some((w, h, bgra)) = decode_image_file_bgra_bounded(path, PREVIEW_IMAGE_MAX_EDGE) {
            PreviewContent::Image {
                width: w,
                height: h,
                bgra,
            }
        } else {
            PreviewContent::Metadata
        }
    } else if let Some((mut text, truncated)) = load_text_preview_bounded(path) {
        if truncated {
            text.push_str("\n\n[…]");
        }
        PreviewContent::Text { text }
    } else {
        PreviewContent::Metadata
    };

    Some(LoadedPreview {
        gen,
        anchor_hwnd,
        file_name,
        size_bytes,
        content,
    })
}

/// Handles `WM_APP_QUICK_LOOK_SPACE` on the UI thread by spawning a bounded background worker
/// (`<= MAX_CONCURRENT_PREVIEWS`) so UIA/COM/WIC never block GlassShell's UI loop.
pub fn handle_quick_look_space_trigger(fg_hwnd_raw: isize, notify_hwnd: HWND) {
    if !QL_ENABLED.load(Ordering::Acquire) {
        return;
    }
    let Some(slot) = PreviewSlotGuard::try_acquire() else {
        return;
    };
    let gen = PREVIEW_GEN.fetch_add(1, Ordering::AcqRel) + 1;
    let notify_raw = notify_hwnd.0 as isize;
    let _ = std::thread::Builder::new()
        .name("glass-quicklook-load".into())
        .spawn(move || {
            let _slot = slot;
            let loaded = catch_unwind(AssertUnwindSafe(|| {
                let path = resolve_selected_explorer_file_bg(fg_hwnd_raw)?;
                load_preview_for_path(&path, fg_hwnd_raw, gen)
            }))
            .ok()
            .flatten();
            if let Some(preview) = loaded {
                if PREVIEW_GEN.load(Ordering::Acquire) == gen {
                    if let Ok(mut g) = PENDING_PREVIEW.lock() {
                        *g = Some(preview);
                    }
                    // SAFETY: Posts ready notification asynchronously to main UI window.
                    unsafe {
                        let _ = PostMessageW(
                            HWND(notify_raw as *mut _),
                            WM_APP_QUICK_LOOK_READY,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            }
        });
}

/// Handles `WM_APP_QUICK_LOOK_READY` on the UI thread and displays the Liquid Glass preview window.
pub fn handle_quick_look_ready(theme: &ThemeConfig, lang: UiLang) {
    let preview = PENDING_PREVIEW.lock().ok().and_then(|mut g| g.take());
    let Some(preview) = preview else {
        return;
    };
    if !QL_ENABLED.load(Ordering::Acquire) {
        return;
    }
    show_loaded_preview(preview, theme, lang);
}

/// Immediately closes the Quick Look window and releases all GPU/pixel memory (`trim_gpu_memory`).
pub fn close_quick_look() {
    QL_WINDOW.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(win) = guard.as_mut() {
                win.hide_and_release();
            }
        }
    });
}

/// Destroys the Quick Look window and uninstalls its hook on application shutdown.
pub fn destroy_quick_look() {
    set_quick_look_enabled(false, HWND::default());
    QL_WINDOW.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(mut win) = guard.take() {
                win.hide_and_release();
                win.comp_blur = None;
                win.backdrop = None;
                QL_WINDOW_HWND.store(0, Ordering::Release);
                if !win.hwnd.0.is_null() {
                    // SAFETY: Destroying owned top-level Quick Look HWND on UI thread teardown.
                    unsafe {
                        let _ = DestroyWindow(win.hwnd);
                    }
                }
            }
        }
    });
}

fn sanitize_single_line_name(raw: &str) -> String {
    raw.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_string()
}

/// Middle-truncates a filename while preserving its extension and leading characters.
pub fn middle_truncate_chars(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_chars {
        return text.to_string();
    }
    if max_chars <= 3 {
        return chars.into_iter().take(max_chars).collect();
    }
    // Preserve up to 10 chars of extension (e.g. `.markdown`, `.HEIC`) if present.
    let ext_len = text
        .rfind('.')
        .map(|dot| text[dot..].chars().count())
        .filter(|&len| (2..=10).contains(&len) && len + 2 < max_chars)
        .unwrap_or(0);
    let tail = if ext_len > 0 {
        ext_len + 2.min(max_chars.saturating_sub(ext_len + 3))
    } else {
        (max_chars - 1) / 3
    };
    let head = max_chars.saturating_sub(tail + 1).max(1);
    let mut out = String::with_capacity(text.len());
    for ch in &chars[..head] {
        out.push(*ch);
    }
    out.push('…');
    for ch in &chars[chars.len() - tail..] {
        out.push(*ch);
    }
    out
}

/// Computes non-overlapping `(dim_rect, ocr_btn_rect)` for the Quick Look image footer.
pub fn compute_quick_look_footer_rects(
    width: f32,
    height: f32,
    desired_btn_w: f32,
    rtl: bool,
) -> (D2D_RECT_F, D2D_RECT_F) {
    let max_btn_w = (width - 110.0).max(120.0);
    let bw = desired_btn_w.clamp(120.0, max_btn_w);
    let bh = 28.0;
    let top = height - bh - 12.0;
    let gap = 12.0;
    if rtl {
        let ocr_r = D2D_RECT_F {
            left: 16.0,
            top,
            right: 16.0 + bw,
            bottom: top + bh,
        };
        let dim_r = D2D_RECT_F {
            left: ocr_r.right + gap,
            top: height - 34.0,
            right: (width - 16.0).max(ocr_r.right + gap),
            bottom: height - 14.0,
        };
        (dim_r, ocr_r)
    } else {
        let ocr_r = D2D_RECT_F {
            left: width - bw - 16.0,
            top,
            right: width - 16.0,
            bottom: top + bh,
        };
        let dim_r = D2D_RECT_F {
            left: 16.0,
            top: height - 34.0,
            right: (ocr_r.left - gap).max(16.0),
            bottom: height - 14.0,
        };
        (dim_r, ocr_r)
    }
}

fn middle_truncate_to_width(
    surface: &GfxSurface,
    text: &str,
    font: &IDWriteTextFormat,
    max_w: f32,
) -> String {
    if max_w <= 8.0 || text.is_empty() {
        return String::new();
    }
    if surface.measure_text_width(text, font) <= max_w {
        return text.to_string();
    }
    let total = text.chars().count();
    let mut lo = 1usize;
    let mut hi = total;
    let mut best = String::from("…");
    while lo <= hi {
        let mid = (lo + hi) / 2;
        let cand = middle_truncate_chars(text, mid);
        if surface.measure_text_width(&cand, font) <= max_w {
            best = cand;
            lo = mid + 1;
        } else if mid == 0 {
            break;
        } else {
            hi = mid - 1;
        }
    }
    best
}

fn measure_wrapped_text_height(
    surface: &GfxSurface,
    text: &str,
    font: &IDWriteTextFormat,
    max_w: f32,
) -> f32 {
    if text.is_empty() || max_w <= 8.0 {
        return 0.0;
    }
    let wide: Vec<u16> = text.encode_utf16().collect();
    // SAFETY: `dwrite_factory` and `font` are live on the UI thread; `GetMetrics` writes a stack struct.
    unsafe {
        if let Ok(layout) = surface
            .dwrite_factory
            .CreateTextLayout(&wide, font, max_w, 65536.0)
        {
            let mut m = windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_METRICS::default();
            if layout.GetMetrics(&mut m).is_ok() && m.height.is_finite() {
                return m.height.max(0.0);
            }
        }
    }
    0.0
}

fn quick_look_radius_dip(tokens: &DesignTokens) -> f32 {
    (R_WINDOW * tokens.radii.scale).clamp(6.0, R_WINDOW + 8.0)
}

impl QuickLookWindow {
    fn body_rect(&self) -> D2D_RECT_F {
        let header_h = 48.0_f32;
        let footer_h = if matches!(self.content, Some(PreviewContent::Image { .. })) {
            50.0_f32
        } else {
            16.0_f32
        };
        D2D_RECT_F {
            left: 16.0,
            top: header_h + 10.0,
            right: (self.width - 16.0).max(17.0),
            bottom: (self.height - footer_h).max(header_h + 11.0),
        }
    }

    fn max_text_scroll(&self) -> f32 {
        let br = self.body_rect();
        let body_h = (br.bottom - br.top).max(1.0);
        (self.text_layout_h - body_h).max(0.0)
    }

    fn refresh_text_layout_height(&mut self) {
        let (Some(ref surface), Some(ref cf), Some(PreviewContent::Text { ref text })) =
            (&self.surface, &self.cached_fonts, &self.content)
        else {
            self.text_layout_h = 0.0;
            return;
        };
        let br = self.body_rect();
        let max_w = (br.right - br.left).max(8.0);
        self.text_layout_h = measure_wrapped_text_height(surface, text, &cf.body, max_w);
        self.text_scroll_px = self.text_scroll_px.clamp(0.0, self.max_text_scroll());
    }

    fn close_btn_rect(&self) -> D2D_RECT_F {
        let rtl = self.lang.is_rtl();
        if rtl {
            D2D_RECT_F {
                left: self.width - 74.0,
                top: 10.0,
                right: self.width - 12.0,
                bottom: 34.0,
            }
        } else {
            D2D_RECT_F {
                left: 12.0,
                top: 10.0,
                right: 74.0,
                bottom: 34.0,
            }
        }
    }

    fn stop_morph(&mut self) {
        self.morphing = false;
        self.morph_last = None;
    }

    fn step_morph(&mut self) {
        let now = std::time::Instant::now();
        let dt = self
            .morph_last
            .map(|t| glass_gfx::FrameClock::clamp_dt((now - t).as_secs_f32()))
            .unwrap_or(1.0 / 60.0);
        self.morph_last = Some(now);
        let cfg = morph_spring(true);
        self.morph_x.config = cfg;
        self.morph_y.config = cfg;
        self.morph_w.config = cfg;
        self.morph_h.config = cfg;
        let ax = self.tokens.motion.step_spring(&mut self.morph_x, dt);
        let ay = self.tokens.motion.step_spring(&mut self.morph_y, dt);
        let aw = self.tokens.motion.step_spring(&mut self.morph_w, dt);
        let ah = self.tokens.motion.step_spring(&mut self.morph_h, dt);
        let nx = self.morph_x.value.round() as i32;
        let ny = self.morph_y.value.round() as i32;
        let nw = self.morph_w.value.round().max(260.0) as i32;
        let nh = self.morph_h.value.round().max(160.0) as i32;
        self.x_px = nx;
        self.y_px = ny;
        self.w_px = nw;
        self.h_px = nh;
        self.width = nw as f32 * 96.0 / self.dpi;
        self.height = nh as f32 * 96.0 / self.dpi;
        let rad_px = (quick_look_radius_dip(&self.tokens) * self.dpi / 96.0).round() as i32;
        if let Some(ref mut cb) = self.comp_blur {
            if self.tokens.effects.blur_enabled {
                cb.set_dark(self.tokens.dark);
                cb.update_pill(0.0, 0.0, nw as f32, nh as f32, rad_px as f32);
            }
        }
        if let Some(ref bd) = self.backdrop {
            if self.tokens.effects.blur_enabled {
                bd.sync_pair_rounded(
                    self.hwnd,
                    HWND_TOPMOST,
                    nx,
                    ny,
                    nw,
                    nh,
                    rad_px,
                    SWP_NOACTIVATE,
                    true,
                );
            }
        } else {
            unsafe {
                let _ = SetWindowPos(self.hwnd, HWND_TOPMOST, nx, ny, nw, nh, SWP_NOACTIVATE);
            }
        }
        if let Some(ref mut s) = self.surface {
            let _ = s.resize(nw.max(1) as u32, nh.max(1) as u32, self.dpi);
        }
        self.render();
        if !(ax || ay || aw || ah) {
            self.stop_morph();
        }
    }

    fn ocr_btn_rect(&self) -> Option<D2D_RECT_F> {
        if !matches!(self.content, Some(PreviewContent::Image { .. })) {
            return None;
        }
        let rtl = self.lang.is_rtl();
        let (_, ocr_r) =
            compute_quick_look_footer_rects(self.width, self.height, self.ocr_btn_w, rtl);
        Some(ocr_r)
    }

    fn hide_and_release(&mut self) {
        self.stop_morph();
        if !self.hwnd.0.is_null() {
            // SAFETY: Hiding owned Quick Look window on UI thread.
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
        if let Some(ref mut cb) = self.comp_blur {
            cb.set_visible(false);
        }
        if let Some(ref bd) = self.backdrop {
            bd.hide();
        }
        self.visible = false;
        QL_WINDOW_OPEN.store(false, Ordering::Release);
        self.bitmap = None;
        self.content = None;
        self.cached_fonts = None;
        self.surface = None;
        self.hover_close = false;
        self.hover_ocr = false;
        self.pressed_ocr = false;
        self.tracking_mouse = false;
        self.text_scroll_px = 0.0;
        self.text_layout_h = 0.0;
        self.ocr_btn_w = 156.0;
        self.ocr_status = OcrUiStatus::Idle;
        glass_gfx::trim_gpu_memory();
    }

    fn start_ocr(&mut self) {
        if self.ocr_status == OcrUiStatus::Running {
            return;
        }
        let Some(PreviewContent::Image {
            width,
            height,
            ref bgra,
        }) = self.content
        else {
            return;
        };
        let Some(slot) = PreviewSlotGuard::try_acquire() else {
            return;
        };
        let pixels = bgra.clone();
        let gen = self.gen;
        let hwnd_raw = self.hwnd.0 as isize;
        self.ocr_status = OcrUiStatus::Running;
        self.render();
        let _ = std::thread::Builder::new()
            .name("glass-quicklook-ocr".into())
            .spawn(move || {
                let _slot = slot;
                let res = recognize_text_from_bgra(width, height, &pixels).map(|r| r.text);
                if let Ok(mut g) = PENDING_OCR.lock() {
                    *g = Some((gen, res));
                }
                // SAFETY: Notifies Quick Look window asynchronously on UI thread.
                unsafe {
                    if IsWindow(HWND(hwnd_raw as *mut _)).as_bool() {
                        let _ = PostMessageW(
                            HWND(hwnd_raw as *mut _),
                            WM_APP_QL_OCR_DONE,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            });
    }

    fn render(&mut self) {
        if !self.visible {
            return;
        }
        let Some(ref surface) = self.surface else {
            return;
        };
        let frame = surface.begin_frame_guard();
        let t = &self.tokens;
        let rtl = self.lang.is_rtl();
        let radius = quick_look_radius_dip(t);
        let header_h = 44.0_f32;
        let footer_h = if matches!(self.content, Some(PreviewContent::Image { .. })) {
            50.0_f32
        } else {
            16.0_f32
        };

        // SAFETY: Valid active D2D frame guarded by `FrameGuard`; every brush/font uses cached pools.
        unsafe {
            let ctx = &surface.d2d_ctx;
            ctx.Clear(Some(
                &windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.0,
                },
            ));

            let outer_r = D2D_RECT_F {
                left: 0.5,
                top: 0.5,
                right: self.width - 0.5,
                bottom: self.height - 0.5,
            };
            let outer_rr = D2D1_ROUNDED_RECT {
                rect: outer_r,
                radiusX: radius,
                radiusY: radius,
            };
            let density = ((t.effects.glass_opacity - 0.15) / 0.80).clamp(0.0, 1.0);
            let pane_rgba = SurfaceRole::ReadingPane.base_rgba(t.dark, t.glass_preset, density);
            if let Ok(bg_b) = surface.get_or_create_brush(color_from_rgba(pane_rgba, None)) {
                ctx.FillRoundedRectangle(&outer_rr, &bg_b);
            }
            draw_specular_rim(surface, outer_r, radius, t, 0.92);

            let gfx_gen = surface.generation();
            let ts_q = (t.text_scale * 100.0).round() as u16;
            let need_fonts = self
                .cached_fonts
                .as_ref()
                .map(|f| f.gfx_gen != gfx_gen || f.ts_q != ts_q || f.rtl != rtl)
                .unwrap_or(true);
            if need_fonts {
                let (Ok(title), Ok(meta), Ok(body), Ok(btn)) = (
                    surface.create_font_ex(
                        t.typography.section_heading,
                        FontWeight::SemiBold,
                        TextAlign::Leading,
                        rtl,
                    ),
                    surface.create_font_ex(
                        t.typography.secondary,
                        FontWeight::Regular,
                        TextAlign::Leading,
                        rtl,
                    ),
                    surface.create_font_ex(
                        t.typography.body,
                        FontWeight::Regular,
                        TextAlign::Leading,
                        rtl,
                    ),
                    surface.create_font_ex(
                        t.typography.secondary,
                        FontWeight::Medium,
                        TextAlign::Center,
                        rtl,
                    ),
                ) else {
                    let _ = frame.finish_immediate(surface);
                    return;
                };
                self.cached_fonts = Some(CachedQuickLookFonts {
                    gfx_gen,
                    ts_q,
                    rtl,
                    title,
                    meta,
                    body,
                    btn,
                });
            }
            let Some(ref cf) = self.cached_fonts else {
                let _ = frame.finish_immediate(surface);
                return;
            };
            let (title_f, meta_f, body_f, btn_f) = (
                cf.title.clone(),
                cf.meta.clone(),
                cf.body.clone(),
                cf.btn.clone(),
            );

            let (Ok(text_b), Ok(muted_b), Ok(div_b), Ok(accent_b), Ok(on_acc_b)) = (
                surface.get_or_create_brush(t.text),
                surface.get_or_create_brush(t.muted),
                surface.get_or_create_brush(t.divider),
                surface.get_or_create_brush(t.accent),
                surface.get_or_create_brush(t.accent_text),
            ) else {
                let _ = frame.finish_immediate(surface);
                return;
            };

            // Full 3-dot macOS traffic lights (Resizable, Card 5H)
            let tl_origin = if rtl {
                D2D_POINT_2F {
                    x: self.width - 14.0 - 52.0,
                    y: 16.0,
                }
            } else {
                D2D_POINT_2F { x: 14.0, y: 16.0 }
            };
            draw_traffic_lights(
                surface,
                tl_origin,
                TrafficLightKind::Resizable,
                self.window_focused,
                self.hover_close,
                t.dark,
            );

            // Header title (middle-truncated, preserves extension) + trailing tabular file size
            let size_txt = format_file_size(self.size_bytes);
            let size_w_dip = surface.measure_text_width(&size_txt, &meta_f).ceil() + 12.0;
            let (title_r, size_r) = if rtl {
                let sr = D2D_RECT_F {
                    left: 16.0,
                    top: 10.0,
                    right: (16.0 + size_w_dip).min(self.width - 120.0),
                    bottom: 34.0,
                };
                let tr = D2D_RECT_F {
                    left: sr.right + 10.0,
                    top: 10.0,
                    right: (self.width - 78.0).max(sr.right + 10.0),
                    bottom: 34.0,
                };
                (tr, sr)
            } else {
                let size_right = self.width - 16.0;
                let sr = D2D_RECT_F {
                    left: (size_right - size_w_dip).max(120.0),
                    top: 10.0,
                    right: size_right,
                    bottom: 34.0,
                };
                let tr = D2D_RECT_F {
                    left: 78.0,
                    top: 10.0,
                    right: (sr.left - 10.0).max(78.0),
                    bottom: 34.0,
                };
                (tr, sr)
            };
            let title_avail_w = (title_r.right - title_r.left).max(0.0);
            let title_disp =
                middle_truncate_to_width(surface, &self.file_name, &title_f, title_avail_w);
            let title_w: Vec<u16> = title_disp.encode_utf16().collect();
            ctx.DrawText(
                &title_w,
                &title_f,
                &title_r,
                &text_b,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
            );
            surface.draw_tabular_line(
                &size_txt,
                t.typography.caption,
                FontWeight::Regular,
                TextAlign::Trailing,
                false,
                size_r,
                t.muted,
            );

            let hair = if t.dark {
                HAIRLINE_DARK
            } else {
                HAIRLINE_LIGHT
            };
            if let Ok(hb) = surface.get_or_create_brush(hair) {
                ctx.DrawLine(
                    D2D_POINT_2F {
                        x: 14.0,
                        y: header_h,
                    },
                    D2D_POINT_2F {
                        x: self.width - 14.0,
                        y: header_h,
                    },
                    &hb,
                    1.0,
                    None,
                );
            }

            let body_r = D2D_RECT_F {
                left: 16.0,
                top: header_h + 10.0,
                right: self.width - 16.0,
                bottom: self.height - footer_h,
            };

            match &self.content {
                Some(PreviewContent::Image { width, height, .. }) => {
                    if let Some(ref bmp) = self.bitmap {
                        let bw = (*width).max(1) as f32;
                        let bh = (*height).max(1) as f32;
                        let avail_w = (body_r.right - body_r.left).max(1.0);
                        let avail_h = (body_r.bottom - body_r.top).max(1.0);
                        let scale = (avail_w / bw).min(avail_h / bh).min(1.0);
                        let dw = bw * scale;
                        let dh = bh * scale;
                        let dx = body_r.left + (avail_w - dw) * 0.5;
                        let dy = body_r.top + (avail_h - dh) * 0.5;
                        let dst = D2D_RECT_F {
                            left: dx,
                            top: dy,
                            right: dx + dw,
                            bottom: dy + dh,
                        };
                        let img_r = concentric_radius(radius, 10.0);
                        let dst_rr = D2D1_ROUNDED_RECT {
                            rect: dst,
                            radiusX: img_r,
                            radiusY: img_r,
                        };
                        let src = D2D_RECT_F {
                            left: 0.0,
                            top: 0.0,
                            right: bmp.width as f32,
                            bottom: bmp.height as f32,
                        };
                        if let Ok(geom) = ctx
                            .GetFactory()
                            .and_then(|f| f.CreateRoundedRectangleGeometry(&dst_rr))
                        {
                            let params = windows::Win32::Graphics::Direct2D::D2D1_LAYER_PARAMETERS1 {
                                contentBounds: dst,
                                geometricMask: std::mem::ManuallyDrop::new(Some(geom.into())),
                                maskAntialiasMode:
                                    windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                                maskTransform: windows::Foundation::Numerics::Matrix3x2::identity(),
                                opacity: 1.0,
                                layerOptions:
                                    windows::Win32::Graphics::Direct2D::D2D1_LAYER_OPTIONS1_NONE,
                                ..Default::default()
                            };
                            if let Ok(layer) = ctx.CreateLayer(None) {
                                ctx.PushLayer(&params, &layer);
                                ctx.DrawBitmap(
                                    &bmp.bitmap,
                                    Some(&dst),
                                    1.0,
                                    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                                    Some(&src),
                                    None,
                                );
                                ctx.PopLayer();
                            }
                            let mut mask = params.geometricMask;
                            std::mem::ManuallyDrop::drop(&mut mask);
                        } else {
                            ctx.DrawBitmap(
                                &bmp.bitmap,
                                Some(&dst),
                                1.0,
                                D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                                Some(&src),
                                None,
                            );
                        }
                        if let Ok(fb) = surface.get_or_create_brush(color_with_alpha(
                            if t.dark {
                                HAIRLINE_DARK
                            } else {
                                HAIRLINE_LIGHT
                            },
                            1.8,
                        )) {
                            ctx.DrawRoundedRectangle(&dst_rr, &fb, 1.0, None);
                        }
                    }
                    // Footer hairline + tabular W × H + ONE Primary Copy Text (OCR) capsule
                    let hair = if t.dark {
                        HAIRLINE_DARK
                    } else {
                        HAIRLINE_LIGHT
                    };
                    if let Ok(hb) = surface.get_or_create_brush(hair) {
                        ctx.DrawLine(
                            D2D_POINT_2F {
                                x: 14.0,
                                y: self.height - footer_h,
                            },
                            D2D_POINT_2F {
                                x: self.width - 14.0,
                                y: self.height - footer_h,
                            },
                            &hb,
                            1.0,
                            None,
                        );
                    }
                    let lbl = match self.ocr_status {
                        OcrUiStatus::Idle => self.lang.t("ql.copy_ocr"),
                        OcrUiStatus::Running => self.lang.t("ql.ocr_running"),
                        OcrUiStatus::Copied => self.lang.t("ql.ocr_copied"),
                        OcrUiStatus::Empty => self.lang.t("ql.ocr_empty"),
                    };
                    let desired_w = surface.measure_text_width(lbl, &btn_f).ceil() + 30.0;
                    let (dim_r, or) =
                        compute_quick_look_footer_rects(self.width, self.height, desired_w, rtl);
                    self.ocr_btn_w = or.right - or.left;
                    let dim_txt = format!("{width} × {height}");
                    surface.draw_tabular_line(
                        &dim_txt,
                        t.typography.caption,
                        FontWeight::Regular,
                        TextAlign::Leading,
                        false,
                        dim_r,
                        t.muted,
                    );
                    draw_button(
                        surface,
                        or,
                        lbl,
                        ButtonVariant::Primary,
                        ControlState {
                            hovered: self.hover_ocr,
                            pressed: self.pressed_ocr,
                            ..ControlState::normal()
                        },
                        t,
                        1.0,
                        rtl,
                    );
                    let _ = (&accent_b, &on_acc_b, &div_b);
                }
                Some(PreviewContent::Text { text }) => {
                    if self.text_layout_h <= 0.0 && !text.is_empty() {
                        let max_w = (body_r.right - body_r.left).max(8.0);
                        self.text_layout_h =
                            measure_wrapped_text_height(surface, text, &body_f, max_w);
                    }
                    let body_h = (body_r.bottom - body_r.top).max(1.0);
                    let max_scroll = (self.text_layout_h - body_h).max(0.0);
                    self.text_scroll_px = self.text_scroll_px.clamp(0.0, max_scroll);
                    ctx.PushAxisAlignedClip(
                        &body_r,
                        windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    );
                    let text_r = D2D_RECT_F {
                        left: body_r.left,
                        top: body_r.top - self.text_scroll_px,
                        right: body_r.right,
                        bottom: body_r.top - self.text_scroll_px + self.text_layout_h.max(body_h),
                    };
                    let tw: Vec<u16> = text.encode_utf16().collect();
                    ctx.DrawText(
                        &tw,
                        &body_f,
                        &text_r,
                        &text_b,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                    );
                    ctx.PopAxisAlignedClip();
                }
                Some(PreviewContent::Metadata) | None => {
                    let msg: Vec<u16> = self
                        .lang
                        .t("ql.preview_unavailable")
                        .encode_utf16()
                        .collect();
                    ctx.DrawText(
                        &msg,
                        &meta_f,
                        &body_r,
                        &muted_b,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
            }
        }
        let _ = frame.finish_immediate(surface);
    }
}

fn rect_hit(r: D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

unsafe extern "system" fn quick_look_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    catch_unwind(AssertUnwindSafe(|| unsafe {
        match msg {
            glass_gfx::WM_APP_GFX_DEVICE_LOST => {
                QL_WINDOW.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if let Some(ref mut surface) = st.surface {
                                if surface.recover_from_device_loss(hwnd, "quick_look") {
                                    st.bitmap = match &st.content {
                                        Some(PreviewContent::Image {
                                            width,
                                            height,
                                            bgra,
                                        }) => {
                                            surface.create_icon_bitmap(*width, *height, bgra).ok()
                                        }
                                        _ => None,
                                    };
                                    st.render();
                                }
                            }
                        }
                    }
                });
                LRESULT(0)
            }
            WM_ACTIVATE => {
                let active = (wparam.0 & 0xFFFF) != 0;
                QL_WINDOW.with(|cell| {
                    if let Ok(mut g) = cell.try_borrow_mut() {
                        if let Some(w) = g.as_mut() {
                            if w.window_focused != active {
                                w.window_focused = active;
                                w.render();
                            }
                        }
                    }
                });
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_CLOSE => {
                close_quick_look();
                LRESULT(0)
            }
            WM_KEYDOWN => {
                let vk = wparam.0 as u16;
                if vk == VK_ESCAPE.0 || vk == VK_SPACE.0 {
                    close_quick_look();
                } else {
                    QL_WINDOW.with(|cell| {
                        if let Ok(mut g) = cell.try_borrow_mut() {
                            if let Some(w) = g.as_mut() {
                                let delta = if vk == VK_DOWN.0 {
                                    36.0
                                } else if vk == VK_UP.0 {
                                    -36.0
                                } else if vk == VK_NEXT.0 {
                                    220.0
                                } else if vk == VK_PRIOR.0 {
                                    -220.0
                                } else {
                                    0.0
                                };
                                if delta != 0.0 {
                                    let max_s = w.max_text_scroll();
                                    w.text_scroll_px = (w.text_scroll_px + delta).clamp(0.0, max_s);
                                    w.render();
                                }
                            }
                        }
                    });
                }
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                let wheel = ((wparam.0 >> 16) & 0xFFFF) as i16;
                QL_WINDOW.with(|cell| {
                    if let Ok(mut g) = cell.try_borrow_mut() {
                        if let Some(w) = g.as_mut() {
                            let max_s = w.max_text_scroll();
                            w.text_scroll_px =
                                (w.text_scroll_px - wheel as f32 * 0.45).clamp(0.0, max_s);
                            w.render();
                        }
                    }
                });
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
                let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                QL_WINDOW.with(|cell| {
                    if let Ok(mut g) = cell.try_borrow_mut() {
                        if let Some(w) = g.as_mut() {
                            if !w.tracking_mouse {
                                let mut tme = TRACKMOUSEEVENT {
                                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                                    dwFlags: TME_LEAVE,
                                    hwndTrack: hwnd,
                                    dwHoverTime: 0,
                                };
                                let _ = TrackMouseEvent(&mut tme);
                                w.tracking_mouse = true;
                            }
                            let x = x_px as f32 * 96.0 / w.dpi;
                            let y = y_px as f32 * 96.0 / w.dpi;
                            let nc = rect_hit(w.close_btn_rect(), x, y);
                            let no = w.ocr_btn_rect().map(|r| rect_hit(r, x, y)).unwrap_or(false);
                            if nc != w.hover_close || no != w.hover_ocr {
                                w.hover_close = nc;
                                w.hover_ocr = no;
                                w.render();
                            }
                        }
                    }
                });
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                QL_WINDOW.with(|cell| {
                    if let Ok(mut g) = cell.try_borrow_mut() {
                        if let Some(w) = g.as_mut() {
                            w.tracking_mouse = false;
                            if w.hover_close || w.hover_ocr || w.pressed_ocr {
                                w.hover_close = false;
                                w.hover_ocr = false;
                                w.pressed_ocr = false;
                                w.render();
                            }
                        }
                    }
                });
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
                let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                QL_WINDOW.with(|cell| {
                    if let Ok(mut g) = cell.try_borrow_mut() {
                        if let Some(w) = g.as_mut() {
                            let x = x_px as f32 * 96.0 / w.dpi;
                            let y = y_px as f32 * 96.0 / w.dpi;
                            if w.ocr_btn_rect().map(|r| rect_hit(r, x, y)).unwrap_or(false) {
                                w.pressed_ocr = true;
                                w.render();
                            }
                        }
                    }
                });
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
                let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                QL_WINDOW.with(|cell| {
                    if let Ok(mut g) = cell.try_borrow_mut() {
                        if let Some(w) = g.as_mut() {
                            let x = x_px as f32 * 96.0 / w.dpi;
                            let y = y_px as f32 * 96.0 / w.dpi;
                            w.pressed_ocr = false;
                            if rect_hit(w.close_btn_rect(), x, y) {
                                w.hide_and_release();
                            } else if w.ocr_btn_rect().map(|r| rect_hit(r, x, y)).unwrap_or(false) {
                                w.start_ocr();
                            } else {
                                w.render();
                            }
                        }
                    }
                });
                LRESULT(0)
            }
            WM_APP_QL_OCR_DONE => {
                if let Some((gen, res)) = PENDING_OCR.lock().ok().and_then(|mut g| g.take()) {
                    QL_WINDOW.with(|cell| {
                        if let Ok(mut g) = cell.try_borrow_mut() {
                            if let Some(w) = g.as_mut() {
                                if w.visible && w.gen == gen {
                                    match res {
                                        Ok(txt) if !txt.trim().is_empty() => {
                                            let _ = copy_text_to_clipboard(&txt);
                                            w.ocr_status = OcrUiStatus::Copied;
                                        }
                                        _ => {
                                            w.ocr_status = OcrUiStatus::Empty;
                                        }
                                    }
                                    w.render();
                                }
                            }
                        }
                    });
                }
                LRESULT(0)
            }
            WM_DPICHANGED => {
                if let Some((new_dpi, r)) = dpi_from_wm_dpichanged(wparam, lparam) {
                    QL_WINDOW.with(|cell| {
                        if let Ok(mut g) = cell.try_borrow_mut() {
                            if let Some(w) = g.as_mut() {
                                w.dpi = new_dpi;
                                w.x_px = r.left;
                                w.y_px = r.top;
                                w.w_px = (r.right - r.left).max(10);
                                w.h_px = (r.bottom - r.top).max(10);
                                w.width = w.w_px as f32 * 96.0 / new_dpi;
                                w.height = w.h_px as f32 * 96.0 / new_dpi;
                                let rad_px =
                                    (w.tokens.radii.window * new_dpi / 96.0).round() as i32;
                                if let Some(ref mut cb) = w.comp_blur {
                                    if w.tokens.effects.blur_enabled {
                                        cb.set_dark(w.tokens.dark);
                                        cb.update_pill(
                                            0.0,
                                            0.0,
                                            w.w_px as f32,
                                            w.h_px as f32,
                                            rad_px as f32,
                                        );
                                    }
                                }
                                if let Some(ref bd) = w.backdrop {
                                    if w.tokens.effects.blur_enabled {
                                        bd.sync_pair_rounded(
                                            hwnd,
                                            HWND_TOPMOST,
                                            w.x_px,
                                            w.y_px,
                                            w.w_px,
                                            w.h_px,
                                            rad_px,
                                            SWP_NOACTIVATE,
                                            true,
                                        );
                                    } else {
                                        let _ = SetWindowPos(
                                            hwnd,
                                            HWND_TOPMOST,
                                            w.x_px,
                                            w.y_px,
                                            w.w_px,
                                            w.h_px,
                                            SWP_NOACTIVATE,
                                        );
                                    }
                                } else {
                                    let _ = SetWindowPos(
                                        hwnd,
                                        HWND_TOPMOST,
                                        w.x_px,
                                        w.y_px,
                                        w.w_px,
                                        w.h_px,
                                        SWP_NOACTIVATE,
                                    );
                                }
                                if let Some(ref mut s) = w.surface {
                                    let _ = s.resize(w.w_px as u32, w.h_px as u32, new_dpi);
                                }
                                w.refresh_text_layout_height();
                                w.render();
                            }
                        }
                    });
                }
                LRESULT(0)
            }
            WM_DESTROY => LRESULT(0),
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }))
    .unwrap_or_else(|_| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
}

fn ensure_quick_look_window(theme: &ThemeConfig, lang: UiLang) -> bool {
    QL_WINDOW.with(|cell| {
        let Ok(mut guard) = cell.try_borrow_mut() else {
            return false;
        };
        if guard.is_some() {
            return true;
        }
        // SAFETY: Creates one reusable hidden `WS_POPUP` Quick Look window on the STA UI thread.
        unsafe {
            let Ok(hinstance) = GetModuleHandleW(None) else {
                return false;
            };
            QL_REG.with(|reg| {
                if !*reg.borrow() {
                    let wc = WNDCLASSEXW {
                        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                        lpfnWndProc: Some(quick_look_wnd_proc),
                        hInstance: hinstance.into(),
                        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                        lpszClassName: w!("GlassShellQuickLook"),
                        ..Default::default()
                    };
                    let _ = RegisterClassExW(&wc);
                    *reg.borrow_mut() = true;
                }
            });
            let Ok(hwnd) = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                w!("GlassShellQuickLook"),
                w!("GlassShell Quick Look"),
                WS_POPUP,
                0,
                0,
                10,
                10,
                HWND::default(),
                HMENU::default(),
                hinstance,
                None,
            ) else {
                return false;
            };
            let tokens = DesignTokens::from_theme(theme);
            let mut comp_blur = None;
            let mut backdrop = None;
            if tokens.effects.blur_enabled {
                match os_backdrop_tier() {
                    OsBackdropTier::Win11RoundedBlur => {
                        comp_blur =
                            RoundedBlurBackdrop::new(hwnd, SurfaceRole::ReadingPane.blur_dip())
                                .ok();
                    }
                    OsBackdropTier::Win10ClippedGlass => {
                        backdrop = GlassBackdropWindow::new_with_blur(tokens.dark, true);
                    }
                    OsBackdropTier::BasicFallback => {}
                }
            }
            let morph_cfg = SpringConfig::SPRING_MORPH;
            QL_WINDOW_HWND.store(hwnd.0 as isize, Ordering::Release);
            *guard = Some(QuickLookWindow {
                hwnd,
                comp_blur,
                backdrop,
                surface: None,
                cached_fonts: None,
                dpi: 96.0,
                width: 640.0,
                height: 460.0,
                x_px: 0,
                y_px: 0,
                w_px: 640,
                h_px: 460,
                morph_x: Spring::new(0.0, morph_cfg),
                morph_y: Spring::new(0.0, morph_cfg),
                morph_w: Spring::new(640.0, morph_cfg),
                morph_h: Spring::new(460.0, morph_cfg),
                morph_last: None,
                morphing: false,
                window_focused: true,
                tokens,
                lang,
                gen: 0,
                file_name: String::new(),
                size_bytes: 0,
                content: None,
                bitmap: None,
                text_scroll_px: 0.0,
                text_layout_h: 0.0,
                ocr_btn_w: 156.0,
                ocr_status: OcrUiStatus::Idle,
                hover_close: false,
                hover_ocr: false,
                pressed_ocr: false,
                tracking_mouse: false,
                visible: false,
            });
            true
        }
    })
}

/// Like `f32::clamp`, but the screen limit wins when it is below the preferred minimum
/// (narrow monitors); `clamp` would panic on `min > max`.
fn clamp_preview_dim(value: f32, min: f32, max: f32) -> f32 {
    value.clamp(min.min(max), max)
}

fn show_loaded_preview(preview: LoadedPreview, theme: &ThemeConfig, lang: UiLang) {
    if !ensure_quick_look_window(theme, lang) {
        return;
    }
    QL_WINDOW.with(|cell| {
        let Ok(mut guard) = cell.try_borrow_mut() else {
            return;
        };
        let Some(w) = guard.as_mut() else {
            return;
        };
        let anchor = HWND(preview.anchor_hwnd as *mut _);
        let mon = monitor_from_window(anchor);
        let dpi = mon.dpi;
        let max_w_dip = ((mon.work_rect.right - mon.work_rect.left) as f32 * 96.0 / dpi * 0.68)
            .clamp(380.0, 820.0);
        let max_h_dip = ((mon.work_rect.bottom - mon.work_rect.top) as f32 * 96.0 / dpi * 0.72)
            .clamp(300.0, 660.0);
        let (w_dip, h_dip) = match &preview.content {
            PreviewContent::Image { width, height, .. } => {
                let iw = (*width).max(240) as f32;
                let ih = (*height).max(180) as f32;
                let scale = ((max_w_dip - 32.0) / iw)
                    .min((max_h_dip - 110.0) / ih)
                    .min(1.0);
                (
                    clamp_preview_dim(iw * scale + 32.0, 400.0, max_w_dip),
                    clamp_preview_dim(ih * scale + 110.0, 300.0, max_h_dip),
                )
            }
            PreviewContent::Text { .. } => (max_w_dip.min(680.0), max_h_dip.min(540.0)),
            PreviewContent::Metadata => (420.0, 180.0),
        };
        let w_px = (w_dip * dpi / 96.0).round() as i32;
        let h_px = (h_dip * dpi / 96.0).round() as i32;
        let cx = mon.work_rect.left + (mon.work_rect.right - mon.work_rect.left) / 2;
        let cy = mon.work_rect.top + (mon.work_rect.bottom - mon.work_rect.top) / 2 - h_px / 2;
        let margin_px = (12.0 * dpi / 96.0).round() as i32;
        let (x_px, y_px, nw, nh) = clamp_popup_rect_in_work_area(
            cx,
            cy,
            w_px,
            h_px,
            mon.work_rect,
            margin_px,
            PopupAlignX::CenterOnAnchor,
            PopupAlignY::BelowAnchor,
        );

        let was_visible = w.visible;
        let prev_rect = (w.x_px, w.y_px, w.w_px, w.h_px);
        w.dpi = dpi;
        // A shown window would read itself, so it keeps the reading it was opened with.
        w.tokens = if was_visible {
            DesignTokens::over_backdrop(theme, w.tokens.backdrop)
        } else {
            DesignTokens::sampled(theme, x_px, y_px, nw, nh)
        };
        w.lang = lang;
        w.gen = preview.gen;
        w.file_name = preview.file_name;
        w.size_bytes = preview.size_bytes;
        w.text_scroll_px = 0.0;
        w.text_layout_h = 0.0;
        w.ocr_btn_w = 156.0;
        w.ocr_status = OcrUiStatus::Idle;
        w.bitmap = None;

        let use_morph = was_visible
            && w.tokens.motion.enabled
            && ((prev_rect.2 - nw).abs() > 2 || (prev_rect.3 - nh).abs() > 2);
        let (init_x, init_y, init_w, init_h) = if use_morph {
            w.morph_x.snap(prev_rect.0 as f32);
            w.morph_y.snap(prev_rect.1 as f32);
            w.morph_w.snap(prev_rect.2 as f32);
            w.morph_h.snap(prev_rect.3 as f32);
            w.morph_x.set_target(x_px as f32);
            w.morph_y.set_target(y_px as f32);
            w.morph_w.set_target(nw as f32);
            w.morph_h.set_target(nh as f32);
            w.morph_last = Some(std::time::Instant::now());
            prev_rect
        } else {
            w.stop_morph();
            w.morph_x.snap(x_px as f32);
            w.morph_y.snap(y_px as f32);
            w.morph_w.snap(nw as f32);
            w.morph_h.snap(nh as f32);
            (x_px, y_px, nw, nh)
        };
        w.x_px = init_x;
        w.y_px = init_y;
        w.w_px = init_w;
        w.h_px = init_h;
        w.width = init_w as f32 * 96.0 / dpi;
        w.height = init_h as f32 * 96.0 / dpi;

        if w.surface.is_none() {
            w.surface =
                GfxSurface::new(w.hwnd, init_w.max(1) as u32, init_h.max(1) as u32, dpi).ok();
        } else if let Some(ref mut s) = w.surface {
            let _ = s.resize(init_w.max(1) as u32, init_h.max(1) as u32, dpi);
        }
        if let PreviewContent::Image {
            width,
            height,
            ref bgra,
        } = preview.content
        {
            w.bitmap = w
                .surface
                .as_ref()
                .and_then(|s| s.create_icon_bitmap(width, height, bgra).ok());
        }
        w.content = Some(preview.content);
        w.visible = true;
        QL_WINDOW_OPEN.store(true, Ordering::Release);

        let rad_px = (quick_look_radius_dip(&w.tokens) * dpi / 96.0).round() as i32;
        if let Some(ref mut cb) = w.comp_blur {
            cb.set_visible(w.tokens.effects.blur_enabled);
            if w.tokens.effects.blur_enabled {
                cb.set_dark(w.tokens.dark);
                cb.update_pill(0.0, 0.0, init_w as f32, init_h as f32, rad_px as f32);
            }
        }
        // SAFETY: Repositions and shows owned Quick Look window on active monitor.
        unsafe {
            if let Some(ref bd) = w.backdrop {
                if w.tokens.effects.blur_enabled {
                    bd.sync_pair_rounded(
                        w.hwnd,
                        HWND_TOPMOST,
                        init_x,
                        init_y,
                        init_w,
                        init_h,
                        rad_px,
                        SWP_SHOWWINDOW,
                        true,
                    );
                } else {
                    bd.hide();
                    let _ = SetWindowPos(
                        w.hwnd,
                        HWND_TOPMOST,
                        init_x,
                        init_y,
                        init_w,
                        init_h,
                        SWP_SHOWWINDOW,
                    );
                }
            } else {
                let _ = SetWindowPos(
                    w.hwnd,
                    HWND_TOPMOST,
                    init_x,
                    init_y,
                    init_w,
                    init_h,
                    SWP_SHOWWINDOW,
                );
            }
            if use_morph {
                w.morphing = true;
            }
            let _ = ShowWindow(w.hwnd, SW_SHOW);
        }
        w.render();
        force_foreground_window(w.hwnd);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uia_focus_filter_allows_file_items_and_blocks_text_inputs() {
        assert!(is_allowed_explorer_focus_control(
            UIA_ListItemControlTypeId.0
        ));
        assert!(is_allowed_explorer_focus_control(
            UIA_DataItemControlTypeId.0
        ));
        assert!(is_allowed_explorer_focus_control(
            UIA_TreeItemControlTypeId.0
        ));
        assert!(!is_allowed_explorer_focus_control(UIA_EditControlTypeId.0));
        assert!(!is_allowed_explorer_focus_control(
            UIA_DocumentControlTypeId.0
        ));
        assert!(!is_allowed_explorer_focus_control(
            UIA_ComboBoxControlTypeId.0
        ));
    }

    #[test]
    fn file_url_decoder_parses_local_percent_encoded_paths_and_blocks_remote() {
        assert_eq!(
            file_url_to_local_path("file:///C:/Users/My%20User/Docs"),
            Some(PathBuf::from(r"C:\Users\My User\Docs"))
        );
        assert_eq!(file_url_to_local_path("file://server/share/folder"), None);
        assert_eq!(file_url_to_local_path("https://example.com/file.png"), None);
    }

    #[test]
    fn text_preview_enforces_512kb_cap_and_rejects_binary_files() {
        let root = std::env::temp_dir().join(format!("glass_ql_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();

        let big = root.join("large.txt");
        let payload = "A".repeat(MAX_TEXT_PREVIEW_BYTES + 1024);
        std::fs::write(&big, &payload).unwrap();
        let (text, truncated) = load_text_preview_bounded(&big).expect("text preview");
        assert!(truncated);
        assert_eq!(text.len(), MAX_TEXT_PREVIEW_BYTES);

        let bin = root.join("binary.bin");
        std::fs::write(&bin, [0x7Fu8, 0x45, 0x4C, 0x46, 0x00, 0x01]).unwrap();
        assert!(load_text_preview_bounded(&bin).is_none());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn preview_slot_guard_caps_concurrent_jobs_at_two() {
        let g1 = PreviewSlotGuard::try_acquire();
        let g2 = PreviewSlotGuard::try_acquire();
        let g3 = PreviewSlotGuard::try_acquire();
        assert!(g1.is_some());
        assert!(g2.is_some());
        assert!(g3.is_none());
        drop(g1);
        assert!(PreviewSlotGuard::try_acquire().is_some());
        drop(g2);
    }

    #[test]
    fn break_ui_filename_middle_truncation_and_footer_rects_stay_disjoint() {
        let long_name = "Q3 Board Deck — FINAL (revised) v12 [approved by legal].pdf";
        let trunc = middle_truncate_chars(long_name, 26);
        assert!(trunc.chars().count() <= 26);
        assert!(trunc.contains('…'));
        assert!(trunc.ends_with(".pdf"));
        assert!(trunc.starts_with("Q3 Board"));

        assert_eq!(sanitize_single_line_name("note\r\nline\t2"), "note  line 2");

        for rtl in [false, true] {
            for width in [380.0_f32, 640.0, 820.0] {
                let (dim_r, ocr_r) = compute_quick_look_footer_rects(width, 460.0, 220.0, rtl);
                assert!(ocr_r.right <= width && ocr_r.left >= 0.0);
                let disjoint = dim_r.right <= ocr_r.left || ocr_r.right <= dim_r.left;
                assert!(
                    disjoint,
                    "footer overlap for width={width} rtl={rtl}: dim={dim_r:?} ocr={ocr_r:?}"
                );
            }
        }
    }

    #[test]
    fn preview_size_clamp_survives_narrow_monitor() {
        // 1080 px portrait at 200 %: max width 380 DIP, preferred minimum 400.
        assert_eq!(clamp_preview_dim(900.0, 400.0, 380.0), 380.0);
        assert_eq!(clamp_preview_dim(100.0, 400.0, 380.0), 380.0);
        assert_eq!(clamp_preview_dim(100.0, 400.0, 820.0), 400.0);
        assert_eq!(clamp_preview_dim(900.0, 400.0, 820.0), 820.0);
    }
}
