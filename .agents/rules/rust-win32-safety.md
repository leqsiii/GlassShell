---
trigger: always_on
description: Strict Rust, unsafe/FFI, Win32 handle, process execution, and taskbar crash-safety rules for GlassShell.
---

# GlassShell — Rust & Win32 Safety Rules

## 1. `unsafe` & FFI Discipline
- Keep `unsafe` blocks minimal and precede every non-trivial block with a `// SAFETY:` comment stating the exact invariant upheld.
- **Alignment**: Never cast `Vec<u8>` (align 1) to aligned Win32 structs (`IP_ADAPTER_ADDRESSES_LH`, `SOCKADDR_IN`, `LangCodePage`, `u16` slices). Allocate properly aligned backing buffers (e.g., `Vec<u64>` / `Layout`) or use `ptr::read_unaligned`.
- **Buffer & pointer validation**: Validate non-null pointers, checked byte lengths, and bounds before passing raw slices to native APIs (`GfxSurface::create_icon_bitmap` must verify `width * height * 4 <= bgra_premul.len()` with checked math; clipboard reads must bound by `GlobalSize`, not unbounded sentinel scans).
- **Win32/COM unions & structs**: Always verify discriminant fields before reading union members (e.g., `medium.tymed == TYMED_HGLOBAL.0 as u32` before `medium.u.hGlobal`). Never index undocumented COM vtables without explicit null/error guards and documented build assumptions.
- **DLL loading**: Never load system DLLs with bare `LoadLibraryW("foo.dll")`; use `GetModuleHandleW` for already-loaded DLLs or `LoadLibraryExW(..., LOAD_LIBRARY_SEARCH_SYSTEM32)`.
- **Untrusted input**: Guard against `NaN`/`Inf` before `f32::clamp` in config loading (`NaN` as `min`/`max` panics), validate UTF-16 surrogate pairs (`0xDC00..=0xDFFF`) before subtracting `0xDC00` in `json.rs`, and bound recursion depth in expression parsers (`calc.rs`).
- **Toolchain parity**: Keep all Win32/FFI types and signatures compiling cleanly under both `x86_64-pc-windows-msvc` (CI) and `x86_64-pc-windows-gnu` (local).

## 2. Zero Unwind / Panic Across `extern "system"` & COM Boundaries
- Every `unsafe extern "system"` function (all `WndProc`s, `SetWinEventHook`, `WH_MOUSE_LL`, `EnumWindows`, `EnumDisplayMonitors`) and every `#[implement(...)]` COM/WinRT method MUST be wrapped in `std::panic::catch_unwind(AssertUnwindSafe(...))` returning a safe fallback (`DefWindowProcW`, `CallNextHookEx`, `FALSE`, `E_FAIL`).
- Never use `RefCell::borrow()` or `RefCell::borrow_mut()` inside any Win32/COM callback or `Drop` invoked during window teardown; always use `try_borrow()` / `try_borrow_mut()`.
- Never hold a `RefCell` borrow or `Mutex` lock across calls that invoke user callbacks, open modal dialogs, call `SetWindowPos`/`SendMessage`, or initialize/call STA COM (which pumps messages and causes re-entrant panics or self-deadlocks as in `tray_reader.rs`).
- Never erase closures to `*mut ()` and cast back to `&mut F` without a re-entrancy guard (`ScopedApplyCb` pattern must forbid concurrent mutable aliasing).
- Never use `RefCell` inside WinRT/COM objects that Windows may call off-thread (`GaussianBlurEffect`); use `Mutex` or atomics.
- Never slice UTF-8 strings by raw byte indices or call `.unwrap()` on fallible data inside callbacks or render paths.

## 3. Win32, GDI, COM, HWND & Direct2D Resource Lifecycles
- **RAII wrappers**: Every owned handle (`HANDLE`, `HDC`, `HBITMAP`, `HICON`, `HRGN`, `HGLOBAL`, `HKEY`, `HWINEVENTHOOK`, `HHOOK`, WinHTTP handles, `WlanFreeMemory` buffers) must be freed on all exit paths, including early error returns and panics:
  - If `SetWindowRgn(hwnd, rgn, ...)` returns `0`, immediately call `DeleteObject(rgn)`.
  - If `GlobalLock` returns null or `SetClipboardData` fails, immediately call `GlobalFree(hmem)`; only call `GlobalUnlock` when `GlobalLock` succeeded.
  - On partial multi-HWND initialization failure (`DockController::create`, `TopBarController::create`, `DwmPreviewPopup::new`), destroy all previously created HWNDs via guard structs.
- **Direct2D `BeginDraw`/`EndDraw` pairing**: Never `return` early between `surface.begin_frame()` and `surface.end_frame*()`. Use a scoped frame guard or `Result`-returning inner closure so `EndDraw` always executes.
- **Device-lost recovery**: Handle `D2DERR_RECREATE_TARGET`, `DXGI_ERROR_DEVICE_REMOVED`, and `DXGI_ERROR_DEVICE_RESET` without gating recovery solely on `GetDeviceRemovedReason().is_err()`.
- **COM apartments**: Always acquire `ComApartmentGuard` before calling COM APIs (`shortcut.rs`, etc.). Drop all thread-local COM/GPU caches (`shutdown_ui_caches_and_gfx`, `shutdown_audio_thread_locals`) before `OleUninitialize()`/`CoUninitialize()`.
- **Modal loops & async `PostMessageW`**: Every nested modal message loop (`flyouts`, `control_center`, `popover`, `confirm_dialog`, `spotlight`, `launchpad`, `settings_ui`, `about`, `powertools`) MUST check `WM_QUIT`, break cleanly, and re-post `PostQuitMessage(msg.wParam.0 as i32)`. Background workers posting `WM_APP_*` to an `HWND` must carry an `Arc<AtomicBool>` / generation token and verify the active flyout/instance still matches to prevent stale or recycled-HWND races.

## 4. Safe Process Spawning, Updater, Backups & Cleanup
- Always resolve Windows binaries via `sys32_exe(...)` / `pwsh_51_exe()` / `win_root_exe(...)` (`GetSystemDirectoryW` / `GetWindowsDirectoryW`), never bare names.
- Never interpolate file paths or user strings into `cmd.exe /C` or PowerShell command strings (paths with `)`, `&`, `%`, `^`, spaces break or inject commands); pass data via environment variables or native Win32 APIs (e.g., `MoveFileExW(MOVEFILE_DELAY_UNTIL_REBOOT)` or dedicated helper args).
- Always quote/escape paths carefully for `ShellExecuteW` and `explorer.exe` (handle trailing `\` before closing quotes). Never use `rundll32.exe` to call non-`CALLBACK` DLL functions like `SetSuspendState` — call the Win32 API directly.
- **Cleanup & backups**:
  - Recursive directory deletion (`remove_dir_best_effort`) and directory sizing (`dir_size_bytes`) MUST check `symlink_metadata` / `file_type().is_symlink()` and NEVER follow NTFS junctions/symlinks or recurse unboundedly.
  - `prune_old_backups` MUST only delete files matching GlassShell's own backup naming/extension and MUST NOT trust imported `custom_backup_dir` paths without explicit user confirmation.
  - Respect `confirm_destructive_actions` before any file deletion, uninstall, or reset.
- **Updater & ZIP archives**:
  - Enforce `zip_store` total entry-count, file-size, and decompressed-byte caps to prevent overlapping-entry ZIP bombs; reject NUL bytes, reserved device names, and duplicate entries.
  - Pre-validate every archive entry path (lexical normalization + component check, never bare `Path::join().starts_with()`) BEFORE calling `tar.exe`, `Expand-Archive`, or `zip_store`.
  - Validate remote `asset.name` as a single plain filename and re-validate hosts on WinHTTP redirects (or disable cross-host redirects). Enforce strict ECDSA P-256 manifest signature verification whenever `RELEASE_SIGNING_PUBLIC_KEY_B64` is non-empty (generated via `scripts/sign-manifest.ps1`).
- **Footprint transparency**: Any persistent file, cache directory, or verified autostart registry key written by GlassShell MUST be declared in `footprint.rs` and passed through `redact_sensitive_text` in logs/diagnostics.

## 5. Taskbar, Work-Area & Input Hook Crash Protection
- **Never strand a hidden taskbar**:
  - Keep `TaskbarGuard` + panic hook + external `--watchdog <pid>` active whenever taskbar hiding is enabled.
  - In the panic hook (`main.rs`), execute `restore_all_hidden_tray_windows()`, `force_restore_taskbar()`, and work-area restoration **FIRST**, each wrapped in its own `catch_unwind`, BEFORE attempting file logging or chaining the default hook.
  - Never let a previously-hidden taskbar poison `taskbar_was_visible = false` and suppress `ShowWindow(SW_SHOW)` during `force_restore_taskbar()`.
  - Persist and restore work areas for **all** monitors with registered AppBars, and validate PID/class (not raw recycled `HWND` alone) when restoring hidden windows during crash recovery.
  - Keep the single-instance mutex handle alive until after all UI/GPU/COM/taskbar teardown completes.
- **Low-level hooks (`WH_MOUSE_LL`)**: Never call synchronous cross-process Win32 APIs (`SetWindowPos` without `SWP_ASYNCWINDOWPOS`, `SendMessage`) or blocking work inside `WH_MOUSE_LL`; keep callbacks sub-millisecond and always recover cleanly if `WM_LBUTTONUP` is missed (e.g., elevated window).
