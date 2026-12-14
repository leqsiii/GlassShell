# GlassShell — Project Guide

**GlassShell** is a native, portable-first Windows 10/11 desktop shell (bottom macOS-style Dock, top Finder Bar with System Tray & Control Center, Spotlight, Launchpad, PowerTools, and Settings Center) written in Rust (`edition = "2021"`, `windows = "0.58"`, zero Electron, zero DLL injection, single `glass_shell.exe` binary).

## Workspace & Module Map (10 Crates)

- `crates/app` (`glass_shell`):
  - `src/main.rs` — GUI entry point (`windows_subsystem = "windows"`), CLI flags (`--version`, `--check-portable`, `--portable`, `--data-dir`, `--watchdog`, `--apply-update`, `--uninstall`/`--uninstall-self`, `--export`, `--import`, `--diagnostics`), single-instance mutex, panic hook, 7 global `SetWinEventHook` hooks, `Alt+Space` hotkey, and unified `GetMessageW` / `PeekMessageW` + `DwmFlush` event loop.
  - `build.rs` — Procedural multi-size (16–256px) icon generator emitting a COFF `.rsrc` object (`RT_ICON` + `RT_GROUP_ICON`, no `RT_MANIFEST`).
- `crates/core` (`glass_core`, pure Rust — `serde`, `toml` only):
  - `config.rs` (schema v3 `AppConfig`, migration, clamping, `ConfigChangeSet`, `PerformanceProfile`/`MemoryBudget`), `topbar_modules.rs` (`topbar_modules.json`), `paths.rs` (portable/custom/AppData resolution, `%GLASSSHELL_DIR%` normalization, log redaction), `meta.rs` (version, repo, `RELEASE_SIGNING_PUBLIC_KEY_B64`).
  - `backup.rs` & `zip_store.rs` (PKZIP Store + CRC-32 backup/restore), `updater.rs` & `semver.rs` & `json.rs` (GitHub release selection, manifest/SHA256SUMS parsing, depth-limited JSON), `cache.rs` (`BoundedLruCache`), `footprint.rs` & `diagnostics.rs`, `logging.rs` (1 MiB rolling log), `spring.rs`, `i18n.rs`/`i18n_catalog.rs`/`i18n_catalog_extra.rs` (25 languages incl. Arabic RTL).
- `crates/gfx` (`glass_gfx`):
  - `surface.rs` — Thread-local `SharedGfxContext` (D3D11 HW/WARP, DXGI, DirectComposition, D2D1, DirectWrite) + per-HWND `GfxSurface` flip-sequential swapchain, bounded LRU brush/gradient/font caches, device-lost recovery, `trim_gpu_memory()`.
  - `backdrop.rs` — `SetWindowCompositionAttribute` (Acrylic/BlurBehind), DWM attributes, `GlassBackdropWindow` companion HWND.
  - `composition_blur.rs` — Win11 WinRT `Windows.UI.Composition` `HostBackdropBrush` + custom COM `GaussianBlurEffect` (`RoundedBlurBackdrop`).
  - `theme.rs` (`DesignTokens`, accent presets, WCAG AA contrast), `motion.rs` (`MotionTokens`, Reduced Motion), `components.rs` (D2D UI primitives), `icons_vec.rs` (vector icons), `popover.rs` (`ActiveModalGuard`, `WH_MOUSE_LL` outside-click, glass context menu), `confirm_dialog.rs`.
- `crates/win_shell` (`glass_win_shell`):
  - Shell & windows: `taskbar.rs` (`Shell_TrayWnd`/`Shell_SecondaryTrayWnd` empty-region + `SW_HIDE`, `TaskbarGuard`), `watchdog.rs` (detached `--watchdog <pid>` crash recovery), `appbar.rs` (`TopAppBarGuard`, `EnumDisplayMonitors`), `windows_tracker.rs` (window inventory, fullscreen/overlap, launch), `tray_reader.rs` (in-process `Shell_TrayWnd` proxy intercepting `WM_COPYDATA` without DLL injection), `global_menu.rs` (MTA UIA menu reader), `window_capture.rs`, `icons.rs`, `shortcut.rs`, `apps_index.rs`.
  - Hardware & OS: `system_ops.rs` (DisplayConfig, power plans/battery, Night Light CloudStore, Win+X, cleanup/uninstall, TLS Core Audio), `system_info.rs` (Wi-Fi/WLAN, WinRT Radios/Network, adaptive `BitBlt` color), `audio_mixer.rs` (Core Audio sessions, `IPolicyConfig`, Spatial Audio), `bluetooth.rs`, `media_session.rs` (WinRT SMTC), `microphone.rs` (ConsentStore + WASAPI), `providers.rs`, `com_guard.rs` (`ComApartmentGuard`), `updater_win.rs` (WinHTTP + CNG BCrypt SHA-256/ECDSA P-256 + 3-tier ZIP extract + rollback swapper), `weather.rs` (Open-Meteo WinHTTP).
- `crates/dock` (`glass_dock`): `window.rs` (`DockController`, `DockHostState`, 3 HWNDs: overlay, backdrop, edge trigger), `model.rs` (layout, spring magnification, pin/reorder), `renderer.rs`, `drop_target.rs` (OLE `IDropTarget`), `preview.rs` (DWM live thumbnail strip).
- `crates/topbar` (`glass_topbar`): `bar.rs` (`TopBarController`, primary + `SecondaryTopBar`, curated + UIA menus), `control_center.rs`, `flyouts.rs` (11 flyout modes), `media_banner.rs`, `weather_flyout.rs`, `power_menu.rs`, `tray_tooltip.rs`, `popover_manager.rs`.
- `crates/spotlight` (`glass_spotlight`): `overlay.rs` (`Alt+Space` search overlay), `calc.rs` (math evaluator).
- `crates/launchpad` (`glass_launchpad`): `lib.rs` (fullscreen paginated 7×5 app drawer).
- `crates/powertools` (`glass_powertools`): `lib.rs` (`PowerToolsManager` conditional hotkeys), `color_picker.rs`, `screen_ruler.rs`, `grab_move.rs` (`WH_MOUSE_LL`), `display_ddc.rs` (DDC/CI + PowerShell WMI worker), `window_tools.rs` (Always-On-Top, Awake, Hopper, Plain Paste, FancyZones, Light Switch), `toast.rs`.
- `crates/settings_ui` (`glass_settings_ui`): `lib.rs` (13-tab modal Settings Center), `tabs.rs`, `model.rs`, `draft.rs` (transactional draft/diff/apply/rollback), `search.rs`, `about.rs`.

## Graphics & Windows System Stack

- **Rendering**: Direct3D 11 (`HARDWARE` with automatic `WARP` fallback) -> `IDXGIFactory2::CreateSwapChainForComposition` (`B8G8R8A8_UNORM`, premultiplied alpha, `FLIP_SEQUENTIAL`, 2 buffers) -> `IDCompositionDevice` + `IDCompositionTarget(topmost = true)` -> Direct2D (`ID2D1DeviceContext`) + DirectWrite (`Segoe UI Variable` -> `Segoe UI`).
- **Glass Backdrop**: Win11 `RoundedBlurBackdrop` (`Windows.UI.Composition` `HostBackdropBrush` + `CLSID_D2D1GaussianBlur`, `DesktopWindowTarget(topmost = false)`) with fallback to companion `GlassBackdropWindow` (`SetWindowCompositionAttribute` `BlurBehind`/`Acrylic` + `DWMWA_SYSTEMBACKDROP_TYPE`).
- **Threading & Shell Interop**: Single STA main UI thread owns all D2D/DComp windows (`thread_local! RefCell<Option<State>>`) and calls `OleInitialize` / `SetProcessDpiAwarenessContext(PER_MONITOR_AWARE_V2)`. Dedicated background threads handle tray proxy (`glass-tray-host`), UIA global menu (`glass-uia-globalmenu`), SMTC media, mic/camera monitor, brightness DDC/CI, app indexing, and WinHTTP/backup I/O, waking the UI thread via `PostMessageW`.

## Build, Check & Verification Commands

```powershell
# Format check
cargo fmt --all -- --check

# Type-check all crates, binaries, and tests
cargo check --workspace --all-targets

# Lint (requires `rustup component add clippy` if absent locally)
cargo clippy --workspace --all-targets

# Full workspace unit tests (currently: glass_core 40, glass_gfx 16, plus win_shell/dock/topbar/etc.)
cargo test --workspace

# Optimized release build (opt-level=3, lto="thin", codegen-units=1, strip=true)
cargo build --release

# Portable ZIP + SHA256SUMS.txt + release-manifest.toml + smoke test
./scripts/build-portable.ps1
.\target\release\glass_shell.exe --version
.\target\release\glass_shell.exe --check-portable

# Runtime CPU/RAM/VRAM/Handle profiling & release manifest ECDSA P-256 signing
./scripts/profile-runtime.ps1
./scripts/sign-manifest.ps1 -GenerateKeyPair   # or -Sign / -Verify
```

## Target OS, Roadmap & Skill Policy

- **Target OS**: Windows 10 (1809+, Build 17763+) and Windows 11. Primary visual/technical focus is **Windows 11 23H2/24H2+** (`RoundedBlurBackdrop` / Mica / 60–360 Hz smoothness) while preserving a clean Win 10 fallback (including rounded-corner clipping).
- **Workflow**: Work in small, isolated batches (1 batch = `cargo check` / `cargo test` + brief report):
  - **Phase 0**: Fix `system_ops.rs:3143-3145` compile errors; achieve 100% green `cargo test --workspace`.
  - **Phase 1 (Safety & Stability)**: `1A` backups/cleanup/`cmd.exe`/NTFS junctions/`rundll32` Sleep + updater/ZIP/WinHTTP redirects + parsers (`config` NaN, `json`, `calc`); `1B` taskbar/WorkArea crash guarantees (`taskbar.rs`, `watchdog.rs`, panic hook, `WM_ENDSESSION`, `WM_QUIT` in modal loops); `1C` `unsafe`/FFI/UB (`catch_unwind`, `ScopedApplyCb`, async `SetWindowPos` in `WH_MOUSE_LL`, `Mutex` in `GaussianBlurEffect`, `BeginDraw`/`EndDraw` RAII, alignment/bounds, handle leaks).
  - **Phase 2 (Zero-Idle & Perf)**: Cache D2D/DirectWrite (`icons_vec.rs`, `TextFormat`), eliminate idle polling & UI-thread blocking, fix `DwmFlush()` fallback and `recover_if_device_lost`.
  - **Phase 3 (Design, UX, Settings Center & Multi-Monitor)**: Premium Settings Center redesign, macOS-leaning glass/spring/control polish, live `WM_SETTINGCHANGE` theme sync, Per-Monitor DPI, explicit Dock/TopBar monitor selector, i18n/RTL fixes.
  - **Phase 4 (GitHub v1.0.0 Release)**: Generate & embed ECDSA P-256 key (`RELEASE_SIGNING_PUBLIC_KEY_B64`), in-app GitHub Bug Report / Feature Request with redacted diagnostics, CI/Release workflows & issue templates.
- **Design Skills Policy (`.agents/skills/`: `emil-design-eng`, `apple-design`, `impeccable`)**:
  - **Phases 0, 1, 2**: Do **NOT** load or activate design skills (save context/tokens).
  - **Phase 3**: Actively use them, translating every principle (spring physics, contrast, hierarchy, specular borders, interaction polish) strictly to native **Rust + Direct3D 11 + Direct2D + DirectComposition** (zero CSS/Web proposals).

## Hard Architectural Invariants (Never Break)

1. **Portable-first, MSVC+GNU parity & zero external runtime**: Single standalone `glass_shell.exe` building cleanly on both `x86_64-pc-windows-msvc` (CI) and `x86_64-pc-windows-gnu` (local). All state lives under `Data/` (or `--data-dir`) with `%GLASSSHELL_DIR%` tokens. Zero admin rights, zero WebView/Electron, zero DLL injection into `explorer.exe`.
2. **Taskbar, Work-Area & Fullscreen Game Safety**: Hiding `Shell_TrayWnd`/`Shell_SecondaryTrayWnd` or registering `TopAppBarGuard` MUST stay paired with RAII restoration, panic-hook recovery, and external `--watchdog`. Instant auto-hide in fullscreen games (DX11/12/Vulkan/borderless) must never regress.
3. **Zero-Idle & RAM Budget**: Idle CPU = `0%` (`GetMessageW` sleep), target idle RAM = **40–60 MB** (hard ceiling **<= 100 MB**). Disabled PowerTools hold zero hooks, hotkeys, and timers.
4. **Full Transparency & Footprint Honesty**: Every file, cache, and verified autostart registry entry created/modified by GlassShell MUST be accurately tracked in Footprint Center (`footprint.rs`) and redacted logs (`redact_sensitive_text`).
5. **Thread-confined COM/GPU teardown & FFI Safety**: Drop all `GfxSurface` instances and UI caches on the UI thread BEFORE `shutdown_shared_gfx()` -> `shutdown_audio_thread_locals()` -> `OleUninitialize()`. Never unwind across `extern "system"`/COM or re-entrantly panic on `RefCell`.
