<p align="center">
  <img src="assets/icon.svg" width="96" height="96" alt="GlassShell">
</p>

<h1 align="center">GlassShell</h1>

<p align="center">
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011%20x64-0078D6?logo=windows&logoColor=white" alt="Platform: Windows 10/11 x64">
  <img src="https://img.shields.io/badge/Rust-Pure%20Native-DEA584?logo=rust&logoColor=black" alt="Built with Rust">
  <img src="https://img.shields.io/badge/Distribution-100%25%20Portable-2ea44f" alt="Portable">
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-blue.svg" alt="License: MIT"></a>
</p>

**A native, portable-first Windows 10/11 desktop shell built in pure Rust — combining macOS-inspired ergonomics, liquid-glass depth, desktop widgets, and zero-overhead utilities in a single executable.**

Built for users who want deep desktop customization, fluid 60–360 Hz spring physics, and a cohesive UI **without** Electron, WebView, or DLL injection into `explorer.exe`.

> **Portable — Zero Installation:** `Download → Extract → Launch → Use`  
> **Native Performance:** Rust + Direct3D 11 + Direct2D + DirectComposition · **0% idle CPU** · **~50 MB idle RAM** · **Zero Electron** · **Zero DLL injection** · **Single `glass_shell.exe`**

---

## Why GlassShell?

- **No Installer, No Clutter:** Extract anywhere (desktop, secondary drive, or USB stick) and run `glass_shell.exe`. Every config, backup, cache, and log stays inside `Data/`. Moving the folder to another PC moves your entire setup.
- **Native GPU Fluidity:** Rendered with Direct3D 11, Direct2D, and DirectComposition (`RoundedBlurBackdrop` on Windows 11 23H2/24H2+, clipped glass fallback on Windows 10 1809+) with 60–360 Hz VSync spring physics and zero idle polling.
- **Safe by Design:** Never injects DLLs into `explorer.exe` and never requires Administrator rights. Taskbar hiding and screen work-area reservation are backed by RAII guards, panic-hook restoration, and an external `--watchdog` recovery process — with instant auto-hide for fullscreen DX11/DX12/Vulkan games.

---

## Screenshots

| Desktop Overview (TopBar + Dock + Liquid Glass) | Control Center (Carousel, Sliders & Live Equalizer) |
| :---: | :---: |
| ![Desktop Overview](docs/screenshots/desktop-overview.jpg) | ![Control Center](docs/screenshots/control-center.jpg) |

| Inset Grouped Settings Center (14 Tabs) | Dock & Liquid Glass Context Menu |
| :---: | :---: |
| ![Settings Center](docs/screenshots/settings-center.jpg) | ![Dock Context Menu](docs/screenshots/dock-context-menu.jpg) |

<details>
<summary><b>More screenshots (TopBar Edit Mode, Media, Spotlight, Launchpad, Quick Look OCR, Widgets, About)</b></summary>

| 3-Zone TopBar Edit Mode | Media Player Popover & Equalizer |
| :---: | :---: |
| ![TopBar Edit Mode](docs/screenshots/topbar-edit-mode.png) | ![Media Popover](docs/screenshots/media-popover.png) |

| Spotlight Search (`Alt + Space`) | Quick Look (`Space`) with Offline OCR |
| :---: | :---: |
| ![Spotlight](docs/screenshots/spotlight.jpg) | ![Quick Look OCR](docs/screenshots/quick-look-ocr.jpg) |

| Fullscreen Launchpad | Desktop Widgets & Snap-to-Grid Guides |
| :---: | :---: |
| ![Launchpad](docs/screenshots/launchpad.jpg) | ![Widget Snap Grid](docs/screenshots/widget-snap-grid.jpg) |

| Media Banner | Desktop Right-Click Shortcut |
| :---: | :---: |
| ![Media Banner](docs/screenshots/media-banner.png) | ![Desktop Context Menu](docs/screenshots/desktop-context-menu.png) |

| About This PC & Diagnostics |
| :---: |
| ![About This PC](docs/screenshots/about-this-pc.jpg) |

</details>

---

## Feature Highlights

### Top Finder Bar, System Tray & Control Center
- **3-Zone Visual Drag & Drop Edit Mode:** Right-click the TopBar → **Customize Top Bar…** (or open **Settings → Top Bar**) to drag modules freely across **Left / Center / Right** zones with spring displacement, live insertion markers, visibility toggles, and instant persistence.
- **Expandable System Tray:** Click the tray arrow (`<` / `>`) for a spring-animated width expansion and symmetric opacity reveal. Drag tray icons across the divider or right-click (**Hide under Arrow** / **Always Show in TopBar**) — saved across restarts by stable app identity with **zero DLL injection**.
- **Control Center, Per-App Audio Routing & Flyouts:** 2-page scrollable tile carousel with Wi-Fi, Bluetooth, Brightness (DDC/CI external monitors & laptop WMI), Audio Mixer with per-app output device routing, Night Light, HDR, Battery, Calendar, Power Menu, and **45+ Media Players & Browsers** (first-class Spotify, Apple Music, YouTube Music, TIDAL, Deezer, VLC, mpv, foobar2000, AIMP, PotPlayer, and more via SMTC + WASAPI fallback).
- **4-Band Audio-Reactive Equalizer & Adaptive Glass Island (Beta):** High-sensitivity WASAPI loopback Goertzel equalizer (zero-idle `Condvar` sleep on pause/fullscreen) integrated contextually inside the TopBar Media Player pill, as an optional standalone `AudioEqualizer` TopBar module, and inside the opt-in adaptive **Glass Island (Beta)** notch.
- **Portable Windows Notification Bridge:** Event-driven zero-identity notification mirroring requiring no package registration or system changes, with 5 banner positions (`TopRight`, `TopCenter`, `BottomCenter`, `BottomRight`, `BottomLeft`) and smooth spring animations.
- **Redesigned macOS-Style Weather Flyout:** Dynamic sky gradients, 3-column metrics card, 5-day temperature spectrum bars, multi-city switching, debounced live search, and automatic city-name localization across all 25 languages (powered by Open-Meteo — no API key, no geolocation).
- **Adaptive Tint & Global Menu:** Adapts the TopBar palette to the active window and surfaces native UIA / curated app menus.

### Desktop Widgets (11 Kinds)
- **11 Native Liquid Glass Widgets:** **Clock** (5 face themes + stopwatch & custom timer), **Calendar** (month navigation), **Weather** (5-day forecast, vector glyphs & multi-city support), **Battery**, **Notes** (5 accent palettes, checklists, inline editor with `Ctrl+A` / `Ctrl+V`), **Photos** (bounded local slideshow), **Notifications** (live media, battery, weather & focus summary), **Media**, **Calculator** (shared exact evaluator), **Smart Stack** (wheel/dot cycling), and **Pinned Window** (live rounded `DwmRegisterThumbnail` mirror).
- **Magnetic Snap-to-Grid & Custom Timers:** Alignment guides against sibling edges, centers, and gutters; drift-free background timers/stopwatches (`1s–24h`) with completion HUD toasts and live Glass Island readout.
- **Draggable Gallery & Inspector Modals:** Manage widgets via **Settings → General** or right-click any widget to open the spring-animated Add Widget Gallery and per-widget Settings modal (with Per-Monitor DPI support and adaptive frost scrims).

### Bottom Dock & Live Previews
- **Fluid Spring Magnification & Smart Deduplication:** Configurable icon size, magnification scale, universal pinned-app deduplication (AUMID, `.lnk` resolution, parent-process grouping, dedicated install subtrees), crisp packaged UWP icons, OLE Drag & Drop pinning, and an optional Windows Start button (with right-click Win+X power menu).
- **Live DWM Window Previews:** Hover running apps for real-time DWM thumbnails with inline media playback controls and one-click window switching.
- **Multi-Monitor, Taskbar Options & Fullscreen Game Aware:** Place Dock and TopBar on the Primary monitor, a specific monitor, or All monitors; customize native Windows Taskbar behavior when Dock is disabled; Per-Monitor DPI v2 support and instant fullscreen game auto-hide.

### Spotlight, Launchpad & 13 Built-In PowerTools
- **Spotlight (`Alt + Space`):** Instant launcher for installed apps, open windows, inline math calculator, optional DPAPI-encrypted clipboard history (`cb`), web search, and GlassShell commands (`Settings`, `Updates`, `Backup`, `Report a Bug`, `Export Diagnostics`, `Footprint`).
- **Launchpad:** Fullscreen paginated app grid with live search, quick pinning, and click-empty-space dismissal.
- **13 Optional PowerTools (All OFF by Default = 0% Overhead):** Always On Top, Awake (prevent sleep), Color Picker, Window Hopper, Plain Text Paste, Light Switch, Screen Ruler, Window Snap Zones & interactive **Spaces Grid** desktop editor (`Shift`+drag snapping), Power Display (DDC/CI brightness), Grab & Move, **Encrypted Clipboard History** (DPAPI `CurrentUser`, excludes password-manager formats), **Quick Look (`Space`)** with offline `Windows.Media.Ocr`, and **Center Window (`Win + Ctrl + Alt + C` + auto-center newly opened windows)**.

### Settings Center, Portable Backups & Transparency
- **14-Tab Inset Grouped Settings Center:** 4 sidebar groups with live cross-category search, VisionOS-inspired translucent liquid glass with optical specular sheen, live OS Dark/Light `WM_SETTINGCHANGE` sync, Windows **High Contrast** & **Reduced Transparency** support, 8 accent presets, UI Density, Text Scale, Reduced Motion, Force-Pad Touchpad Haptics, and **Performance Profiles** (`Low Resource` / `Balanced` / `High Quality`).
- **25 Languages + Full RTL Support:** Auto-detects OS language across English, Українська, Русский, العربية (RTL), Deutsch, Français, Español, 日本語, 한국어, 简体中文, 繁體中文, Polski, Türkçe, Italiano, Português (BR/PT), Nederlands, Čeština, Slovenčina, Magyar, Ελληνικά, Български, Svenska, Tiếng Việt, and ไทย.
- **Portable Backup & Restore:** Pure-Rust ZIP snapshots with CRC-32 verification, `%GLASSSHELL_DIR%` portable path normalization, category-selective restore, and automatic pre-update backups.
- **System Footprint Center:** Full visibility into every directory, file, and verified opt-in autostart registry entry (`HKCU\...\Run\GlassShell`) touched by GlassShell, plus granular cleanup and clean self-uninstall.
- **In-App Signed Updater & Feedback:** Checks `github.com/leqsiii/GlassShell/releases` over HTTPS (`Stable` / `Beta`), verifies **SHA-256** + **ECDSA P-256** manifest signatures, rolls back automatically on failure, and provides one-click **Report a Bug**, **Export Diagnostics (.zip)**, **Request Feature**, and **Discussions**.

---

## Portable Quick Start

1. Download the latest `GlassShell-vX.Y.Z-Windows-x64-Portable.zip` from [GitHub Releases](https://github.com/leqsiii/GlassShell/releases).
2. Extract the archive into any writable folder (e.g. `D:\Apps\GlassShell\` or a USB drive).
3. Run `glass_shell.exe`.
4. All runtime state remains self-contained next to the executable:
   ```text
   GlassShell/
   ├── glass_shell.exe
   ├── portable.mode
   ├── README.md
   ├── LICENSE
   ├── CHANGELOG.md
   ├── Data/
   │   ├── Config/        (config.toml, topbar_modules.json, manifest.toml, update_history.toml)
   │   ├── Backups/       (portable ZIP configuration backups)
   │   ├── Cache/
   │   ├── Logs/          (rolling redacted glass_shell.log)
   │   ├── Themes/
   │   └── Profiles/
   └── Updates/           (downloaded update ZIPs, staging & rollback)
   ```

---

## Default Hotkeys & CLI Flags

| Shortcut | Action |
|---|---|
| `Alt + Space` | Open Spotlight search, calculator & quick commands |
| Right-click TopBar → **Customize Top Bar…** | Enter 3-Zone TopBar Drag & Drop Edit Mode (`Esc` to exit) |
| Click Tray Arrow (`<` / `>`) | Expand/collapse hidden System Tray icons |
| Right-click Dock Start icon | Open Windows Win+X Power User menu |
| Right-click any Desktop Widget | Configure, add, lock, or remove widgets |
| PowerTools shortcuts | Configurable per tool in **Settings → PowerTools** (off by default) |

| CLI Command | Description |
|---|---|
| `glass_shell.exe --version` | Print application version |
| `glass_shell.exe --check-portable` | Verify portable mode and print resolved `Data/` paths |
| `glass_shell.exe --portable` / `--data-dir <path>` | Force portable mode or point to a custom data directory |
| `glass_shell.exe --export <backup.zip\|config.toml>` | Export portable settings snapshot |
| `glass_shell.exe --import <backup.zip\|config.toml>` | Import & migrate a settings snapshot |
| `glass_shell.exe --diagnostics <diagnostics.zip>` | Export redacted diagnostics bundle |
| `glass_shell.exe --uninstall` / `--uninstall-self` | Restore Windows Taskbar & Work Area, clean verified entries, and remove data |

---

## System Requirements

| Requirement | Details |
|---|---|
| **OS** | Windows 10 1809 (Build 17763)+ or Windows 11 (64-bit x64); best visual fidelity on **Windows 11 23H2/24H2+** |
| **CPU** | Any 64-bit `x86_64` processor (**0% idle CPU** via kernel `GetMessageW` sleep) |
| **GPU** | Direct3D 11 (Feature Level 10.0+); automatic **D3D11 WARP** software fallback in VMs/RDP |
| **Privileges** | Standard user account — **no Administrator rights required** |

---

## Signing, Security & AI Transparency

- **Windows SmartScreen / Authenticode:** Official `glass_shell.exe` binaries do **not** currently carry a paid Authenticode certificate, so Windows SmartScreen may show an *"Unknown publisher"* prompt on first launch. Full source code is auditable and builds locally in minutes.
- **Signed Updates (`SHA-256` + `ECDSA P-256`):** Official GitHub Releases ship with `SHA256SUMS.txt`, `release-manifest.toml`, and a detached `release-manifest.sig`. The built-in updater verifies both the `SHA-256` digest and `ECDSA P-256` signature via native Windows CNG (`BCrypt`) over HTTPS before staging any update.
- **Zero Telemetry:** No analytics, crash uploads, or background tracking. Logs and diagnostics ZIPs automatically redact Windows usernames and tokens. See [SECURITY.md](SECURITY.md) for details.
- **AI-Assisted Development:** For transparency, GlassShell is developed iteratively with [Google Antigravity](https://antigravity.google) (Gemini 4 Neon) under strict Rust/Win32 safety rules, automated formatting/linting (`cargo clippy -- -D warnings`), and a full workspace unit-test suite covering config migration, ZIP safety, i18n, and CNG cryptographic verification.

---

## Building from Source

Requires the Rust toolchain (`1.75+`) on Windows (`x86_64-pc-windows-msvc` or `x86_64-pc-windows-gnu`):

```powershell
# Verify formatting, lints, and all unit tests
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# Build release binary + Portable ZIP + SHA256SUMS.txt + release-manifest.toml
./scripts/build-portable.ps1
```

---

## Feedback & Documentation

- **Bug Report:** Open **Settings → Updates & About → Report a Bug** (or Spotlight → `Report a Bug`) for a pre-filled [GitHub Bug Report](https://github.com/leqsiii/GlassShell/issues/new?template=bug_report.yml), and attach **Export Diagnostics (.zip)** if helpful.
- **Ideas & Questions:** Submit a [Feature Request](https://github.com/leqsiii/GlassShell/issues/new?template=feature_request.yml) or join [GitHub Discussions](https://github.com/leqsiii/GlassShell/discussions).

| Guide | Topic |
|---|---|
| [CHANGELOG.md](CHANGELOG.md) | Release history & upgrade notes |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | 11-crate workspace & rendering model |
| [docs/PORTABLE_GUIDE.md](docs/PORTABLE_GUIDE.md) | Portable layout & moving between PCs |
| [docs/UPDATE_SYSTEM.md](docs/UPDATE_SYSTEM.md) | Signed updater, verification & rollback |
| [docs/BACKUP_AND_CLEANUP.md](docs/BACKUP_AND_CLEANUP.md) | Backups, footprint tracking & uninstall |
| [docs/RELEASE_GUIDE.md](docs/RELEASE_GUIDE.md) | Building, signing & publishing releases |
| [SECURITY.md](SECURITY.md) & [CONTRIBUTING.md](CONTRIBUTING.md) | Security policy & contribution guidelines |

## License

MIT License — see [LICENSE](LICENSE).
