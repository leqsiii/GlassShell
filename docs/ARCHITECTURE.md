# GlassShell Architecture

GlassShell is organized as an 11-crate Rust workspace targeting 64-bit Windows 10 (1809+, Build 17763+) and Windows 11.

## Crate Map

| Crate | Responsibility |
|---|---|
| `glass_core` | Centralized metadata (`meta.rs`), portable path resolution (`paths.rs`), versioned configuration & migration (`config.rs`), 25-language localization (`i18n.rs`, `i18n_catalog.rs`), SemVer (`semver.rs`), JSON parser (`json.rs`), PKZIP store (`zip_store.rs`), rolling logger (`logging.rs`), backup/restore (`backup.rs`), footprint manifest (`footprint.rs`), redacted diagnostics (`diagnostics.rs`), update metadata/selection (`updater.rs`), spring physics (`spring.rs`), design primitives & surface roles (`design.rs`), widget model (`widgets.rs`) |
| `glass_gfx` | Direct3D 11 + Direct2D + DirectComposition swap-chain surfaces (`surface.rs`), DWM Acrylic/BlurBehind backdrop helpers (`backdrop.rs`), unified `DesignTokens` & accent presets (`theme.rs`), vector icons (`icons_vec.rs`), glass popovers (`popover.rs`), motion tokens (`motion.rs`), composition blur (`composition_blur.rs`), UI primitives (`components.rs`, `color_editor.rs`, `confirm_dialog.rs`) |
| `glass_win_shell` | Win32 shell interop: window tracking (`windows_tracker.rs`), safe tray mirroring (`tray_reader.rs`), AppBar (`appbar.rs`), taskbar hiding/restoring (`taskbar.rs`), crash watchdog (`watchdog.rs`), GSMTC media (`media_session.rs`), Core Audio mixer (`audio_mixer.rs`), WinHTTP/BCrypt GitHub updater (`updater_win.rs`), hardware/battery/cleanup (`system_ops.rs`, `system_info.rs`) |
| `glass_dock` | Bottom Dock controller, layout/physics model, renderer, OLE Drag & Drop target, DWM live window preview strip |
| `glass_topbar` | Top Finder Bar, Global Menu, System Tray host, Control Center, Wi-Fi/Bluetooth/Sound/Battery/Media/Calendar/Weather flyouts, Media track-change banner |
| `glass_widgets` | Native Liquid Glass desktop widgets (11 kinds: Clock, Calendar, Weather, Battery, Notes, Photos, Notifications, Media, Stack, Calculator, Pinned Window), custom timer/stopwatch popup, Add Widget Gallery, and per-widget Settings inspector |
| `glass_spotlight` | Instant `Alt + Space` search overlay, calculator, window switcher, system commands |
| `glass_launchpad` | Fullscreen paginated app launcher with search & pinning |
| `glass_powertools` | 14 opt-in toggles in `PowerToolsConfig` (0% overhead when disabled) |
| `glass_settings_ui` | 15-tab D2D Settings Center, search bar, Backup & Restore UI, System Footprint Center, async Update Center, About PC dialog |
| `glass_shell` (`crates/app`) | Entry point, CLI handlers, single-instance mutex, `SetWinEventHook` + `GetMessageW`/`DwmFlush` loop, `WM_SETTINGCHANGE` theme sync, startup update check |

## Runtime Resource & Rendering Model

Backdrop tiers, device matrix, window flags and budgets: [`design/PLATFORM.md`](design/PLATFORM.md). Design code: [`design/DESIGN.md`](design/DESIGN.md), [`design/MOTION.md`](design/MOTION.md).

- **Zero-Idle Kernel Sleep**: When no springs or transitions are active, the main loop sleeps in `GetMessageW` (0.0% CPU / 0.0% GPU).
- **DWM VSync Presentation**: During animations, frames are paced by `DCompositionWaitForCompositorClock` (fallback `DwmFlush()`) and snap immediately when `Reduced Motion` or `animations.enabled = false` is active.
- **Hardware Adaptation**: Attempts `D3D_DRIVER_TYPE_HARDWARE` when `performance.hardware_acceleration = true`; falls back automatically to `D3D_DRIVER_TYPE_WARP` if unavailable.
- **Swap chain**: D3D11 → `IDXGIFactory2::CreateSwapChainForComposition` (`B8G8R8A8_UNORM`, premultiplied alpha, `FLIP_SEQUENTIAL`, 2 buffers) → `IDCompositionTarget(topmost = true)` → `ID2D1DeviceContext` + DirectWrite (`Segoe UI Variable` → `Segoe UI`).
- **Glass backdrop**: Win11 `RoundedBlurBackdrop` (`HostBackdropBrush` + Gaussian blur, `DesktopWindowTarget(topmost = false)`), else a companion `GlassBackdropWindow` (`SetWindowCompositionAttribute` BlurBehind/Acrylic).

## Threading

A single STA UI thread owns all D2D/DComp windows (`thread_local! RefCell<Option<State>>`) and calls `OleInitialize` and `SetProcessDpiAwarenessContext(PER_MONITOR_AWARE_V2)`. Background threads run the tray proxy, UIA global menu, SMTC media, mic/camera monitor, DDC/CI brightness, app indexing and WinHTTP/backup I/O, and wake the UI with `PostMessageW`.

## CLI (`crates/app/src/main.rs`)

See [CODEBASE_MAP.md](CODEBASE_MAP.md), section 5.
