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

**A native, portable desktop shell for Windows 10/11, written in pure Rust. It brings a macOS-like layout, liquid glass, desktop widgets and light utilities in one executable.**

It is for people who want to customize their desktop and get smooth animations and a consistent interface **without** Electron, WebView or DLL injection into `explorer.exe`.

> **Portable (no installation):** `Download -> Extract -> Launch -> Use`  
> **Native Performance:** Rust + Direct3D 11 + Direct2D + DirectComposition · **0.02% idle CPU** · **~30-40 MB idle RAM** · **Zero Electron** · **Zero DLL injection** · **Single `glass_shell.exe`**

---

## Why GlassShell?

- **No installer, no clutter:** Extract it anywhere (desktop, another drive or a USB stick) and run `glass_shell.exe`. All settings, backups, cache and logs stay inside `Data/`. If you move the folder to another PC, your whole setup moves with it.
- **Smooth on the GPU:** Neutral Liquid Glass (`#1A1A1C` / `#F5F6F8`), native blur on Windows 11 with a clipped fallback on Windows 10, and spring animations synced to the screen refresh. At idle it uses about `0.02%` CPU and close to `30-40 MB` of RAM. Active audio visualizers add some CPU load, so turn them off in Settings if battery life matters most.
- **Safe by design:** It never injects DLLs into `explorer.exe` and never needs Administrator rights. If the app crashes, the taskbar and the screen work area are restored, including by a separate `--watchdog` process. It hides instantly for fullscreen DX11/DX12/Vulkan games.

---

## Screenshots

| Desktop Overview (TopBar + Dock + Liquid Glass) | Settings Center |
| :---: | :---: |
| ![Desktop Overview](docs/screenshots/desktop-overview.jpg) | ![Settings Center](docs/screenshots/settings-center.jpg) |

| Liquid Glass Color Editor | Live-Preview Widget Gallery |
| :---: | :---: |
| ![Color Editor](docs/screenshots/color-editor.jpg) | ![Widget Gallery](docs/screenshots/widget-gallery.jpg) |

<details>
<summary><b>More screenshots (Dock Menu, TopBar Edit Mode, Media, Desktop Menu)</b></summary>

| Dock & Liquid Glass Context Menu | 3-Zone TopBar Edit Mode |
| :---: | :---: |
| ![Dock Context Menu](docs/screenshots/dock-context-menu.jpg) | ![TopBar Edit Mode](docs/screenshots/topbar-edit-mode.png) |

| Media Player Popover & Visualizer | Media Banner |
| :---: | :---: |
| ![Media Popover](docs/screenshots/media-popover.png) | ![Media Banner](docs/screenshots/media-banner.png) |

| Desktop Right-Click Shortcut |
| :---: |
| ![Desktop Context Menu](docs/screenshots/desktop-context-menu.png) |

</details>

---

## Feature Highlights

### Start Menu
- **GlassShell Start menu:** Pinned and recent items, all apps, your account picture and folders, power, and one search over apps, settings and files. Open it with the Dock Start button or a single tap on `Win`. You can also keep the Windows menu on `Win`. Thanks to [xCDZ4](https://github.com/xCDZ4/GlassShell/tree/cdz) for the idea.

### Top Finder Bar, System Tray & Control Center
- **Adaptive Top Bar with edit mode:** The bar merges into maximized apps without a gap. You can choose its style and drag items between the left, center and right zones (`Customize Top Bar…`). Changes are saved at once.
- **Expandable system tray:** Click the tray arrow (`<` / `>`) to open hidden icons with a spring animation. Drag icons across the divider or right-click them (**Hide under Arrow** / **Always Show in TopBar**). The choice is remembered after a restart, with **no DLL injection**.
- **Control Center and flyouts:** Subpages with a two-step `Esc`, Wi-Fi disconnect and location prompt, Bluetooth discovery, Energy Saver switch, brightness for several displays (DDC/CI and WMI) with Night Light, a combined Calendar and Notification Center, Windows sound sync, an audio mixer with output choice per app, a power menu, and support for **45+ media players and browsers** (SMTC with a WASAPI fallback) with a `LIVE` label for streams.
- **Audio visualizers and Glass Island (Beta):** 5-bar and 28-bar visualizers that stop using the CPU on silence or pause, an outer rim that reacts to the beat (`Subtle` / `Medium` / `Strong`), the `Visualizer Duo` palette, and **Glass Island (Beta)** with `Home`, `Shelf` and `Devices` tabs and live timer controls.
- **Notification history and `Win+P`:** Windows notifications wait in a queue in the Glass Island and stay in its history. The Island also has its own projection menu.
- **Windows notification bridge:** Shows Windows notifications in GlassShell banners without registering a package or changing the system. You can pick one of 5 banner positions (`TopRight`, `TopCenter`, `BottomCenter`, `BottomRight`, `BottomLeft`).
- **macOS-style weather flyout:** Sky gradients, a 3-column metrics card, 5-day temperature bars, several cities, live search and city names in all 25 languages (Open-Meteo, no API key and no geolocation).
- **Adaptive tint and global menu:** The TopBar colors follow the active window, and the bar shows the app menu.

### Desktop Widgets (11 Kinds)
- **11 native widgets:** **Clock** (5 face themes, stopwatch and custom timer), **Calendar** (month navigation), **Weather** (5-day forecast, several cities), **Battery**, **Notes** (5 accent palettes, checklists, inline editor with `Ctrl+A` / `Ctrl+V`), **Photos** (local slideshow), **Notifications** (media, battery, weather and focus summary), **Media**, **Calculator**, **Smart Stack** (switch with the wheel or dots) and **Pinned Window** (a live preview of a window).
- **Battery of earphones and mice:** Charge of AirPods and Beats (left, right and case, in steps of 10%) and of some 2.4 GHz mice on CompX receivers, with a low battery notice. Also shown in the Glass Island, and for earphones in the Bluetooth flyout and Control Center.
- **Snap to grid and timers:** Alignment guides for edges, centers and gaps. Timers and stopwatches (`1s-24h`) keep correct time in the background, survive a restart and show a message when they finish.
- **Gallery and edit mode:** Right-click a widget or open **Settings → General** to add widgets with a live preview, change their settings, edit the layout and manage Smart Stacks. Each monitor keeps its own DPI.

### Bottom Dock & Live Previews
- **Spring magnification and no duplicate icons:** You can set the icon size and magnification. The Dock recognizes apps correctly, shows sharp Store app icons, supports drag and drop pinning, has a `Launchpad` menu and `Start → System Tools`, hides quickly and can react to the music beat.
- **Live window previews:** Hover over a running app to see its windows, control media and switch with one click.
- **Several monitors and games:** A Top Bar on every screen with its own layout, or one bar split over two screens. Choose the screens for the Glass Island, let the Dock follow the pointer, decide what the Windows taskbar does when the Dock is off, and have everything hide for fullscreen games.

### Spotlight, Launchpad & 14 Built-In PowerTools
- **Spotlight (`Alt + Space`):** Opens apps and windows, does math, searches the web, shows clipboard history (`cb`, optional and encrypted with DPAPI) and runs GlassShell commands (`Settings`, `Updates`, `Backup`, `Report a Bug`, `Export Diagnostics`, `Footprint`).
- **Launchpad:** A fullscreen app grid with pages, live search and quick pinning. Click an empty area to close it.
- **On by default:** **Glass Alt+Tab (`Alt + Tab`)**, a grid of live window thumbnails with a `Desktop` tile that stays out of the way of fullscreen games. **Center Window** (`Win + Ctrl + Alt + C`), which also centers new windows, is optional.
- **12 optional PowerTools (off by default and free when off):** Always On Top, Awake (prevent sleep), Color Picker, Window Hopper, Plain Text Paste, Light Switch, Screen Ruler, Window Snap Zones with the **Spaces Grid** editor (`Shift`+drag), Power Display (DDC/CI brightness), Grab & Move, **Clipboard History (`cb`)** encrypted with DPAPI (with a 5-minute pause, password managers are skipped) and **Quick Look (`Space`)** with offline text recognition.

### Settings Center, Portable Backups & Transparency
- **Settings with 17 pages:** 4 sidebar groups, tiles with pictures, a preview that stays pinned while the page scrolls, separate *Displays* and *Glass Island* pages, `↺ Reset Section`, `Ctrl+F` search (English, Russian and hotkeys), Liquid Glass modes (`Off` / `Subtle` / `Prism`), a color editor (RGB/HSL/HEX, eyedropper, contrast check), `Glass Tint 0-15%`, `Visualizer Duo`, safe migration from `%APPDATA%\GlassShell`, dark and light theme sync, high contrast and reduced transparency, and **performance profiles** (`Low Resource` / `Balanced` / `High Quality`).
- **25 languages with full RTL support:** The app picks your system language: English, Українська, Русский, العربية (RTL), Deutsch, Français, Español, 日本語, 한국어, 简体中文, 繁體中文, Polski, Türkçe, Italiano, Português (BR/PT), Nederlands, Čeština, Slovenčina, Magyar, Ελληνικά, Български, Svenska, Tiếng Việt and ไทย.
- **Backup and restore:** ZIP backups with a CRC-32 check, portable paths through `%GLASSSHELL_DIR%`, restore by category and an automatic backup before each update.
- **System footprint:** See every folder, file and autostart registry entry (`HKCU\...\Run\GlassShell`) that GlassShell uses, clean them one by one or uninstall completely.
- **Signed updates and feedback:** The app checks `github.com/leqsiii/GlassShell/releases` over HTTPS (`Stable` / `Beta`), verifies **SHA-256** and **ECDSA P-256** signatures, rolls back if an update fails, and has **Report a Bug**, **Export Diagnostics (.zip)**, **Request Feature** and **Discussions** buttons.

---

## Portable Quick Start

1. Download the latest `GlassShell-v1.1.0-Windows-x64-Portable.zip` (includes 18 built-in wallpapers in `Wallpapers\`) from [GitHub Releases](https://github.com/leqsiii/GlassShell/releases).
2. Extract the archive into any writable folder (e.g. `D:\Apps\GlassShell\` or a USB drive).
3. Run `glass_shell.exe`.
4. All runtime state remains self-contained next to the executable:
   ```text
   GlassShell/
   ├── glass_shell.exe
   ├── portable.mode
   ├── README.md
   ├── LICENSE
   ├── THIRD_PARTY_NOTICES.md
   ├── CHANGELOG.md
   ├── Wallpapers/          (18 built-in wallpapers: glassshell-01.jpg ... glassshell-18.jpg)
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
| `Win` (single tap) | Open the GlassShell Start menu (can be changed in Settings) |
| `Alt + Space` | Open Spotlight search, calculator & quick commands |
| `Alt + Tab` | Glass Alt+Tab Switcher with `Desktop` tile (bypasses exclusive D3D games) |
| `Win + Ctrl + Alt + C` | Center active window on its monitor work area |
| Right-click TopBar → **Customize Top Bar…** | Enter drag-only Top Bar Edit Mode (`Esc` to exit) |
| Click Tray Arrow (`<` / `>`) | Expand/collapse hidden System Tray icons |
| Right-click Dock Start icon | Open Windows Win+X Power User menu |
| Right-click any Desktop Widget | Configure, add, lock, or remove widgets |
| Optional PowerTools shortcuts | Configurable per tool in **Settings → PowerTools** (off by default) |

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
| **CPU** | Any 64-bit `x86_64` processor (**0.02% idle CPU** / closer to **30-40 MB idle RAM** via kernel `GetMessageW` sleep; active audio visualizers add a bit of CPU load and can be disabled in Settings for maximum battery life or lightness) |
| **GPU** | Direct3D 11 (Feature Level 10.0+); automatic **D3D11 WARP** software fallback in VMs/RDP |
| **Privileges** | Standard user account: **no Administrator rights required** |

---

## Signing, Security & AI Transparency

- **Windows SmartScreen / Authenticode:** Official `glass_shell.exe` binaries do **not** currently carry a paid Authenticode certificate, so Windows SmartScreen may show an *"Unknown publisher"* prompt on first launch. Full source code is auditable and builds locally in minutes.
- **Signed Updates (`SHA-256` + `ECDSA P-256`):** Official GitHub Releases ship with `SHA256SUMS.txt`, `release-manifest.toml`, and a detached `release-manifest.sig`. The built-in updater verifies both the `SHA-256` digest and `ECDSA P-256` signature via native Windows CNG (`BCrypt`) over HTTPS before staging any update.
- **Zero Telemetry:** No analytics, crash uploads, or background tracking. Logs and diagnostics ZIPs automatically redact Windows usernames and tokens. See [SECURITY.md](SECURITY.md) for details.
- **AI-Assisted Development:** For transparency, I develop GlassShell iteratively with [Google Antigravity](https://antigravity.google) (Gemini 4 Neon) under strict Rust/Win32 safety rules, automated formatting/linting (`cargo clippy -- -D warnings`), and a full workspace unit-test suite covering config migration, ZIP safety, i18n, and CNG cryptographic verification.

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

MIT License: see [LICENSE](LICENSE).
