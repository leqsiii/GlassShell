# GlassShell OS v2.2: GPU Fluidity, Multi-Device Matrix & RAM Budget (`PLATFORM.md`)

> Formerly `docs/design/ARCHITECTURE.md`; section numbers are unchanged (code comments citing `ARCHITECTURE.md` §1/§2/§4 refer to this file).
> Scope: OS backdrop tiers, device matrix, window flags, ergonomics, budgets. Crate map and runtime model: [`../ARCHITECTURE.md`](../ARCHITECTURE.md). Materials: [`DESIGN.md`](DESIGN.md). Springs, pacing, Reduced Motion: [`MOTION.md`](MOTION.md).

---

## 1. Native GPU Fluidity & OS Backdrop Tiers (Zero DLL Injection)
Single process-wide `ID3D11Device` + `ID2D1Device` + `IDCompositionDevice` shared by ALL windows (WARP software rasterizer fallback when GPU acceleration is off or unavailable).

| OS / Hardware Tier | Detection | Backdrop Implementation | Edge & Motion |
|---|---|---|---|
| **Tier 1 · Windows 11 23H2/24H2+** | `build >= 22631` (incl. `25H2`/`26H2`+) | **`RoundedBlurBackdrop`** via `DirectComposition` (hardware blur clipped cleanly to concentric rounded geometry, zero jagged corners/halos) | Full `Off / Subtle / Prism` (D3D11 HLSL edge shader: `Planned`, not implemented), `60-360 Hz` VSync springs |
| **Tier 2 · Windows 10 1809+ (→ Win11 22H2)** | `build >= 17763 && < 22631` | **Clipped Glass Fallback**: rounded geometry clip + safe composition blur/acrylic where stable or high-craft translucent `#1A1A1C`/`#F5F6F8` frost (zero opaque black corner artifacts!) | Full D2D `Off / Subtle / Prism` rim, `60-360 Hz` VSync springs |
| **Tier 3 · WARP / Battery Saver / High Contrast** | Energy saver of Windows / WARP / `SPI_GETHIGHCONTRAST` | Lightweight frosted/solid surface honoring Windows High Contrast palette | Degrades `Prism` HLSL → D2D `Subtle` or `Off`; smooth non-stuttering motion |

---

## 2. Multi-Device & Hardware Adaptive Matrix (Event-Driven, Zero Polling)
Evaluated once on startup and updated strictly on `WM_DEVICECHANGE`, `WM_DISPLAYCHANGE`, and `PBT_APMPOWERSTATUSCHANGE`:

| Device Class | Detection Rule | Automatic UX / Default Adaptation |
|---|---|---|
| **Desktop PC** | No system battery (`BatteryFlag & 128 != 0`) | Hide `Battery Indicator` in `Welcome` & `Top Bar`; hide `[🔋]` in `Control Center` footer; hide battery-only sliders in `Battery & Power` (show `Power Mode` + `Keep Awake` only) |
| **Laptop** | Battery present, display `> 9"` | Show `Battery`, `Wi-Fi`, `Bluetooth`; blur goes off by itself with the energy saver; expose `Touchpad haptics` **only** if Precision Haptic Touchpad detected |
| **Handheld / Touch (`≤ 9"`)** | Battery + compact screen `<= 9"` + touch digitizer | Default `UI Density = Spacious` (`>= 40 DIP` hit targets), wider Dock spacing (`12 DIP`), quick `On-screen keyboard` access in Accessibility |
| **Low-End / Legacy** | `<= 6 GB RAM`, `<= 2` logical threads, or WARP | `PerformanceProfile::LowResource`, picked at startup (blur off until it is turned on in Settings, no live previews, `Chromatic Edge = Off`, lighter blur, cache `<= 8 MB`, target `< 25 MB` idle RAM) |
| **Ethernet-Only / No BT** | Missing Wi-Fi or Bluetooth adapter | Swap `Wi-Fi` tile/indicator dynamically to **`Ethernet / Network`** (`Connected · 1 Gbps`); cleanly hide `Bluetooth` tile/indicator instead of showing a dead toggle |
| **Multi-Monitor** | `count(HMONITOR) > 1` | `Per-Monitor DPI v2` (`100-200%`), independent per-monitor `Chameleon Top Bar`, per-monitor `Game Silence` (secondary stays live!), multi-display `Brightness [🖥 >]` (internal + DDC/CI externals), `L4` overlays open on cursor's active monitor |

---

## 3. Win32 Window Flags, Focus & Hit-Test Contract (Zero Click Barriers)
- **L1 Desktop Widgets**: `WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP`; cached rounded `SetWindowRgn` (+2px pad, safe `DeleteObject`); activates only on `Notes`/`Calculator` click; anchored against `Win+D`.
- **L2 Shell Chrome (`Top Bar`, `Dock`, `Island`)**: `WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP`, `MA_NOACTIVATE`; dynamic `SetWindowRgn` tracks exact visible pill + magnified Dock icon bounds.
- **L3 Popovers & Color Editor**: `MA_NOACTIVATE` (activates only on text input click); dynamic `SetWindowRgn`; temporary `WH_MOUSE_LL` on the dedicated `glass-mouse-hook` thread installed **ONLY** while an L3 popover is open (immediately unhooked on close).
- **L4 Command Overlays**: Active foreground + keyboard on cursor's monitor; restores prior HWND on `Esc`/`Enter`.
- **L5 Utility Windows & 10 Modal Sheets**: Chrome-less DComp window; child modal disables parent (`EnableWindow(parent, FALSE)`) + `45%` scrim.
- **L6 Click-Through HUDs**: `WS_EX_TRANSPARENT | WS_EX_NOACTIVATE`; interactive Toasts remove `WS_EX_TRANSPARENT` strictly inside exact card `SetWindowRgn` on hover.

---

## 4. Conflict Resolution, Micro-Ergonomics & Zero Idle Polling
- **Zero Idle Polling Invariant**: **NO** busy loops and **NO** `16-100ms` idle timers anywhere. Wake strictly on OS events (`SetWinEventHook`, `WM_DEVICECHANGE`, `PBT_APMPOWERSTATUSCHANGE`, `WM_DISPLAYCHANGE`, `WM_DWMCOLORIZATIONCOLORCHANGED`, `FileTransferMonitor` `INFINITE` sleep, notification database watch). **CPU and RAM are read only while the `Performance` page of Settings is visible.** The Top Bar has one timer for the clock: once a minute, or once a second if seconds are shown (`compute_topbar_telemetry_delay_ms`).
- **140ms Trigger Toggle Guard** · **Strict L3 Exclusion & L4 Preemption** · **Single `Win` tap (`<300ms`, 140ms debounce) vs `Win+Combo`** · **Top Bar Zero-Overlap Width Budget** (hide menus → truncate media → collapse tray behind `‹`) · **Chameleon Top Bar** (WCAG `L > 0.45 → Dark Ink`) · **Dock Clearance in Editors** (`>= 16 DIP` above Dock or auto-hide).
- **Mouse Micro-Ergonomics**: Scroll `Volume` (`±2%`) / middle-click `Mute`; Scroll `Battery/Display` (`±5%` incl. DDC/CI); Middle-click `Live DWM Preview` closes window (`WM_CLOSE`).
- **Auto `Focus / DND` + Fullscreen Game Silence (CS2 / FACEIT Safe)**: Per-monitor `QUNS_RUNNING_D3D_FULL_SCREEN` / borderless fullscreen detection suspends `L1`, `L2`, `L6` (unless `Show Over Fullscreen & Games` opted in) & `audio_viz` (`0% CPU/GPU`).
- **Clipboard Privacy**: Skip password managers + `Pause Clipboard (5m)` toggle.
- **Always-On Watchdog & Portable Safety**: Restores Taskbar & `SHAppBarMessage` work-area on crash; zero hardcoded paths (`glass_core::paths` -> `Data/`); strictly per-user `HKCU` opt-in tracked in `System Footprint`.

---

## 5. RAM (target `40-60 MB`, hard cap `<= 100 MB`) & `0% Idle CPU` Budget
Measured numbers and limits: [`../PROJECT_CANON.md`](../PROJECT_CANON.md) section 4. The table is the first estimate, kept for its rules.

| Subsystem | Design estimate | Rule |
|---|---|---|
| **1 Shared GPU Context** | `~14-18 MB` | Single `ID3D11Device` + `ID2D1Device` + `IDCompositionDevice` (WARP fallback) |
| **Always-Resident (L1 + L2)** | `~10-14 MB` | Only `Top Bar`, `Dock`, active `Island`, visible `Widgets` |
| **Lazy Eviction (L3 / L4 / L5)** | **`0 MB` idle** | The window, its swap chain and thumbnails exist only while it is open |
| **Shared Brushes, Fonts & Shaders** | `~2-3 MB` | Cached `IDWriteTextFormat`, stop collections, `< 64 KB` Color Editor S/V bitmap, `< 4 KB` HLSL bevel |
| **Bounded Icon / Art Caches** | `<= 4-16 MB` (`Balanced`) | LRU icons (`32-64px`) + single `128×128px` album art (`64 KB`); `HighQuality` (picked at `>= 8` threads and 16 GB RAM) allows up to `64 MB` |
| **Rust Runtime & Event Loops** | `~4-6 MB` | Zero Electron/WebView2, zero polling threads |
| **TOTAL IDLE WORKING SET** | **target `40-60 MB`, hard cap `<= 100 MB`** | **Strict `0% idle CPU`** |
---

## 6. Dock Context Menu Positioning & Lock Invariants
- While ANY Dock context menu is open: freeze Dock magnification wave, lock `SPRING_DOCK_HIDE` (never auto-hide), and clamp menu anchor strictly **`>= 10 DIP` above `max(dock_top, hovered_icon_magnified_top)`**: menu and caret MUST NEVER overlap magnified icons (`Steam`) or Dock body (`PowerShell`/`Edge`).
- Horizontal clamp keeps menu `>= 8 DIP` inside the active monitor work area.
- `Launchpad` context menu handler MUST dispatch strictly to `LaunchpadMenu` (never fall through to `StartWinXMenu`).