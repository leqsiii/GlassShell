//! Attaching windows to the desktop.

use super::*;

/// Discovered Windows desktop host hierarchy for attaching desktop widgets/layers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DesktopHostInfo {
    /// Target child-attachment container (`WorkerW` child/sibling, or `Progman` fallback).
    pub parent_hwnd: isize,
    /// Top-level `Progman` window handle.
    pub progman_hwnd: isize,
    /// `SHELLDLL_DefView` desktop icon host, when present.
    pub defview_hwnd: Option<isize>,
    /// Top-level desktop window that owns `SHELLDLL_DefView` (`Progman` on Win11 24H2+,
    /// or the top-level `WorkerW` containing `SHELLDLL_DefView` on Classic Win10/11).
    pub owner_hwnd: isize,
    pub mode: DesktopAttachMode,
    /// Whether `parent_hwnd` or `progman_hwnd` carries `WS_EX_LAYERED` (triggers the Win11 24H2 `1x1` fix).
    pub parent_is_layered: bool,
}

/// Pure 3-mode desktop host classifier (unit-testable without a live Explorer session).
pub fn classify_desktop_host(
    progman_hwnd: isize,
    progman_layered: bool,
    defview_in_progman: Option<isize>,
    workerw_child_in_progman: Option<(isize, bool)>,
    classic_worker_host: Option<isize>,
    classic_defview: Option<isize>,
    classic_worker_sibling: Option<(isize, bool)>,
) -> Option<DesktopHostInfo> {
    if progman_hwnd == 0 {
        return None;
    }
    if let Some(defview) = defview_in_progman.filter(|&h| h != 0) {
        if let Some((workerw, worker_layered)) = workerw_child_in_progman.filter(|&(h, _)| h != 0) {
            return Some(DesktopHostInfo {
                parent_hwnd: workerw,
                progman_hwnd,
                defview_hwnd: Some(defview),
                owner_hwnd: progman_hwnd,
                mode: DesktopAttachMode::Win11RaisedDesktop24H2,
                parent_is_layered: worker_layered || progman_layered,
            });
        }
        return Some(DesktopHostInfo {
            parent_hwnd: progman_hwnd,
            progman_hwnd,
            defview_hwnd: Some(defview),
            owner_hwnd: progman_hwnd,
            mode: DesktopAttachMode::Win11RaisedDesktop24H2,
            parent_is_layered: progman_layered,
        });
    }

    if let Some((sibling_workerw, worker_layered)) = classic_worker_sibling.filter(|&(h, _)| h != 0)
    {
        let owner_hwnd = classic_worker_host
            .filter(|&h| h != 0)
            .unwrap_or(progman_hwnd);
        return Some(DesktopHostInfo {
            parent_hwnd: sibling_workerw,
            progman_hwnd,
            defview_hwnd: classic_defview.filter(|&h| h != 0),
            owner_hwnd,
            mode: DesktopAttachMode::ClassicWorkerW,
            parent_is_layered: worker_layered,
        });
    }

    Some(DesktopHostInfo {
        parent_hwnd: progman_hwnd,
        progman_hwnd,
        defview_hwnd: classic_defview.filter(|&h| h != 0),
        owner_hwnd: progman_hwnd,
        mode: DesktopAttachMode::ProgmanFallback,
        parent_is_layered: progman_layered,
    })
}

pub(super) struct ClassicWorkerSearchCtx {
    pub(super) host_workerw: Option<HWND>,
    pub(super) sibling_workerw: Option<HWND>,
    pub(super) defview: Option<HWND>,
}

pub(super) unsafe extern "system" fn find_classic_workerw_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
    catch_unwind(AssertUnwindSafe(|| {
        if lparam.0 == 0 {
            return BOOL(0);
        }
        // SAFETY: `lparam` points to stack-owned `ClassicWorkerSearchCtx` during `EnumWindows`.
        let ctx = unsafe { &mut *(lparam.0 as *mut ClassicWorkerSearchCtx) };
        // SAFETY: Querying child `SHELLDLL_DefView` and next sibling `WorkerW` via Win32 `FindWindowExW`.
        unsafe {
            if let Ok(defview) = FindWindowExW(
                hwnd,
                HWND::default(),
                w!("SHELLDLL_DefView"),
                PCWSTR::null(),
            ) {
                if !defview.0.is_null() {
                    ctx.host_workerw = Some(hwnd);
                    ctx.defview = Some(defview);
                    if let Ok(sibling) =
                        FindWindowExW(HWND::default(), hwnd, w!("WorkerW"), PCWSTR::null())
                    {
                        if !sibling.0.is_null() {
                            ctx.sibling_workerw = Some(sibling);
                        }
                    }
                    return BOOL(0);
                }
            }
        }
        BOOL(1)
    }))
    .unwrap_or(BOOL(0))
}

/// Discovers the current Windows desktop shell host (`Win11RaisedDesktop24H2`, `ClassicWorkerW`,
/// or `ProgmanFallback`) safely, wrapping all `EnumWindows` callbacks in `catch_unwind`.
pub fn discover_desktop_host() -> Option<DesktopHostInfo> {
    // SAFETY: Standard Win32 shell window discovery (`FindWindowW`, `SendMessageTimeoutW`,
    // `FindWindowExW`, `GetWindowLongPtrW`, `EnumWindows`) with `catch_unwind` callback guard.
    unsafe {
        let progman = FindWindowW(w!("Progman"), PCWSTR::null()).ok()?;
        if progman.0.is_null() {
            return None;
        }

        // Ask Explorer to ensure the desktop WorkerW layer exists (0xD, 1 for Win11 24H2+).
        let mut msg_result: usize = 0;
        let _ = SendMessageTimeoutW(
            progman,
            WM_SPAWN_WORKERW,
            WPARAM(0x0000_000D),
            LPARAM(0x0000_0001),
            SMTO_ABORTIFHUNG,
            1000,
            Some(&mut msg_result),
        );

        let progman_ex = GetWindowLongPtrW(progman, GWL_EXSTYLE) as u32;
        let progman_layered = (progman_ex & WS_EX_LAYERED.0) != 0;

        let defview_in_progman = FindWindowExW(
            progman,
            HWND::default(),
            w!("SHELLDLL_DefView"),
            PCWSTR::null(),
        )
        .ok()
        .filter(|h| !h.0.is_null());

        if let Some(defview) = defview_in_progman {
            let mut workerw_child =
                FindWindowExW(progman, HWND::default(), w!("WorkerW"), PCWSTR::null())
                    .ok()
                    .filter(|h| !h.0.is_null());
            if workerw_child.is_none() {
                let _ = SendMessageTimeoutW(
                    progman,
                    WM_SPAWN_WORKERW,
                    WPARAM(0),
                    LPARAM(0),
                    SMTO_ABORTIFHUNG,
                    1000,
                    Some(&mut msg_result),
                );
                workerw_child =
                    FindWindowExW(progman, HWND::default(), w!("WorkerW"), PCWSTR::null())
                        .ok()
                        .filter(|h| !h.0.is_null());
            }

            let worker_pair = workerw_child.map(|w| {
                let w_ex = GetWindowLongPtrW(w, GWL_EXSTYLE) as u32;
                let w_layered = (w_ex & WS_EX_LAYERED.0) != 0;
                // Keep child WorkerW strictly behind SHELLDLL_DefView so desktop icons stay intact.
                let _ = SetWindowPos(
                    w,
                    defview,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                let _ = ShowWindow(w, SW_SHOWNOACTIVATE);
                (w.0 as isize, w_layered)
            });

            return classify_desktop_host(
                progman.0 as isize,
                progman_layered,
                Some(defview.0 as isize),
                worker_pair,
                None,
                None,
                None,
            );
        }

        // Classic Win10 / Win11 (<= 23H2) path.
        let _ = SendMessageTimeoutW(
            progman,
            WM_SPAWN_WORKERW,
            WPARAM(0),
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            1000,
            Some(&mut msg_result),
        );

        let mut search = ClassicWorkerSearchCtx {
            host_workerw: None,
            sibling_workerw: None,
            defview: None,
        };
        let _ = EnumWindows(
            Some(find_classic_workerw_cb),
            LPARAM(&mut search as *mut ClassicWorkerSearchCtx as isize),
        );

        let sibling_pair = search.sibling_workerw.map(|w| {
            let w_ex = GetWindowLongPtrW(w, GWL_EXSTYLE) as u32;
            let _ = ShowWindow(w, SW_SHOWNOACTIVATE);
            (w.0 as isize, (w_ex & WS_EX_LAYERED.0) != 0)
        });

        classify_desktop_host(
            progman.0 as isize,
            progman_layered,
            None,
            None,
            search.host_workerw.map(|h| h.0 as isize),
            search.defview.map(|h| h.0 as isize),
            sibling_pair,
        )
    }
}

/// Pure guard helper for `WM_WINDOWPOSCHANGING` on desktop-attached windows:
/// returns `true` when an external shell reshuffle is trying to apply `SWP_HIDEWINDOW`
/// while GlassShell itself did not request an internal hide.
pub const fn should_strip_external_hide(allow_internal_hide: bool, wp_flags: u32) -> bool {
    !allow_internal_hide && (wp_flags & SWP_HIDEWINDOW.0) != 0
}

/// Attaches a `1×1` newly-created window as a child of `host.parent_hwnd` using the Win11 24H2+
/// `1×1` layered-fix sequence:
/// 1. Caller creates `hwnd` at `(screen_x, screen_y)` with size `1×1` on the target display.
/// 2. Applies `WS_EX_LAYERED` (+ `SetLayeredWindowAttributes(..., 255, LWA_ALPHA)` when not using
///    `WS_EX_NOREDIRECTIONBITMAP`) if the desktop host is layered / Win11 24H2+.
/// 3. Converts style to `WS_CHILD | WS_CLIPSIBLINGS` and calls `SetParent(hwnd, parent)`.
/// 4. Maps `(screen_x, screen_y)` into `parent`'s client coordinates and resizes to `(w_px, h_px)`
///    with `SWP_FRAMECHANGED` (avoiding the 24H2 black-surface bug).
pub fn attach_desktop_child_1x1(
    hwnd: HWND,
    host: &DesktopHostInfo,
    screen_x: i32,
    screen_y: i32,
    w_px: i32,
    h_px: i32,
    behind_defview: bool,
) -> bool {
    if hwnd.0.is_null() || host.parent_hwnd == 0 {
        return false;
    }
    let parent = HWND(host.parent_hwnd as *mut _);
    // SAFETY: Validated non-null `hwnd` and `parent` handles; verifies `IsWindow` and `GetParent`
    // and rolls back `WS_POPUP` style cleanly if `SetParent` fails.
    unsafe {
        if !IsWindow(hwnd).as_bool() || !IsWindow(parent).as_bool() {
            return false;
        }
        let orig_style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        let orig_ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let needs_layered =
            host.parent_is_layered || host.mode == DesktopAttachMode::Win11RaisedDesktop24H2;
        if needs_layered && (orig_ex & WS_EX_LAYERED.0) == 0 {
            let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, (orig_ex | WS_EX_LAYERED.0) as isize);
            if (orig_ex & WS_EX_NOREDIRECTIONBITMAP.0) == 0 {
                let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
            }
        }

        let child_style = (WS_CHILD.0 | WS_CLIPSIBLINGS.0) as isize;
        let _ = SetWindowLongPtrW(hwnd, GWL_STYLE, child_style);
        let _ = SetParent(hwnd, parent);
        let actual_parent = GetParent(hwnd).unwrap_or_default();
        if actual_parent != parent {
            let _ = SetParent(hwnd, HWND::default());
            let _ = SetWindowLongPtrW(hwnd, GWL_STYLE, orig_style);
            let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, orig_ex as isize);
            return false;
        }

        let mut pt = [POINT {
            x: screen_x,
            y: screen_y,
        }];
        let _ = MapWindowPoints(HWND::default(), parent, &mut pt);
        let insert_after = if behind_defview {
            host.defview_hwnd
                .filter(|&h| h != 0 && host.parent_hwnd == host.progman_hwnd)
                .map(|h| HWND(h as *mut _))
                .unwrap_or(HWND_TOP)
        } else {
            HWND_TOP
        };

        SetWindowPos(
            hwnd,
            insert_after,
            pt[0].x,
            pt[0].y,
            w_px.max(1),
            h_px.max(1),
            SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW,
        )
        .is_ok()
    }
}

/// Attaches an interactive top-level `WS_POPUP` DirectComposition widget window to the desktop
/// host owner (`Progman` on Win11 24H2+ Raised Desktop, or the `WorkerW` hosting `SHELLDLL_DefView`
/// on Classic Win10/11) via `GWLP_HWNDPARENT`, then resizes it from `1×1` to `(w_px, h_px)`.
///
/// This preserves `CreateDesktopWindowTarget` (`RoundedBlurBackdrop`), DirectComposition,
/// per-monitor `WM_DPICHANGED`, and mouse input while keeping desktop widgets alive across Win+D.
pub fn attach_desktop_popup_owner_1x1(
    hwnd: HWND,
    host: &DesktopHostInfo,
    screen_x: i32,
    screen_y: i32,
    w_px: i32,
    h_px: i32,
) -> bool {
    if hwnd.0.is_null() || host.owner_hwnd == 0 {
        return false;
    }
    let owner = HWND(host.owner_hwnd as *mut _);
    // SAFETY: Validated non-null `hwnd` and live `owner` window (`Progman` / `WorkerW`).
    // Setting `GWLP_HWNDPARENT` on a `WS_POPUP` sets its Win32 owner without changing it to `WS_CHILD`.
    unsafe {
        if !IsWindow(hwnd).as_bool() || !IsWindow(owner).as_bool() {
            return false;
        }
        let _ = SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, owner.0 as isize);
        SetWindowPos(
            hwnd,
            windows::Win32::UI::WindowsAndMessaging::HWND_BOTTOM,
            screen_x,
            screen_y,
            w_px.max(1),
            h_px.max(1),
            SWP_NOACTIVATE | SWP_FRAMECHANGED,
        )
        .is_ok()
    }
}

/// Clears the desktop owner (`GWLP_HWNDPARENT = 0`) so a widget (e.g. topmost `PinnedWindow`)
/// can float above application windows freely.
pub fn detach_desktop_popup_owner(hwnd: HWND) {
    if hwnd.0.is_null() {
        return;
    }
    // SAFETY: Validated non-null live `hwnd`.
    unsafe {
        if IsWindow(hwnd).as_bool() {
            let _ = SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, 0);
        }
    }
}
