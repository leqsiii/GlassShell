# GlassShell

**A native, portable-first Windows 10/11 desktop shell built in pure Rust — for anyone who wants more out of the Windows desktop than stock UI allows.**

If you've ever felt boxed in by the default Windows taskbar and wished for genuine desktop customization, macOS-inspired ergonomics, smooth liquid-glass physics, and useful built-in tools **without** installing bloated Electron shells or injecting DLLs into `explorer.exe`, **GlassShell** was built for you.

> **100% Portable — Zero Installation**: `Download → Extract → Launch → Use`  
> **100% Native Performance**: Pure Rust + Direct3D 11 + Direct2D + DirectComposition · **0% idle CPU** · **~50 MB idle RAM** · **Zero Electron** · **Zero DLL injection** · **Single `glass_shell.exe` binary**

---

## Why GlassShell?

- **No Installer, No Mess**: Drop the folder anywhere (desktop, second drive, or USB stick) and run `glass_shell.exe`. Every config, backup, cache, and log lives cleanly inside `Data/`. Moving the folder to another PC brings your entire setup along.
- **Native Metal-Class Fluidity on Windows**: Rendered directly on the GPU with Direct3D 11, Direct2D, and DirectComposition (`RoundedBlurBackdrop` on Windows 11 23H2/24H2+, clean clipped glass fallback on Windows 10 1809+) with 60–360 Hz VSync spring physics and zero idle polling.
- **Safe by Design**: Never injects DLLs into `explorer.exe` and never requires Administrator rights. Taskbar hiding and screen work-area reservation are backed by RAII guards, panic-hook restoration, and an external `--watchdog` recovery process — plus instant auto-hide for fullscreen DX11/DX12/Vulkan games.

---

## Screenshots & Preview

> *Visual preview placeholders — add your captured screenshots under `docs/screenshots/` before publishing `v1.0.0`.*

| Desktop Overview (TopBar + Dock + Glass Depth) | 3-Zone TopBar Edit Mode & Smooth System Tray |
| :---: | :---: |
| ![Desktop Overview](docs/screenshots/desktop-overview.png) | ![TopBar Edit Mode and System Tray](docs/screenshots/topbar-edit-tray.png) |

| Inset Grouped Settings Center (13 Tabs) | Control Center, Flyouts & Launchpad |
| :---: | :---: |
| ![Settings Center](docs/screenshots/settings-center.png) | ![Control Center and Launchpad](docs/screenshots/control-center-launchpad.png) |

---

## Feature Highlights

### Top Finder Bar & Bartender-Style System Tray
- **3-Zone Visual Drag & Drop Edit Mode**: Right-click the TopBar → **Customize Top Bar…** (or open **Settings → Top Bar**) to drag modules freely inside and across **Left / Center / Right** zones with spring slot displacement, live insertion markers, visibility toggles, and instant save without restarting.
- **Smooth System Tray (macOS / Bartender Style)**: Click the tray arrow (`<` / `>`) for a spring-animated width expansion, opacity clip-mask reveal, and 180° chevron rotation. Drag tray icons across the divider or right-click (**Hide under Arrow** / **Always Show in TopBar**) — preferences persist across restarts by stable app identity with **zero DLL injection**.
- **Apple-Style Control Center & Flyouts**: Wi-Fi, Bluetooth, Brightness (DDC/CI external monitors & laptop WMI), per-app Audio Mixer & output switcher, Night Light, HDR, Media Player with artwork & seek bar, Battery, Calendar, Weather, and Power Menu.
- **Adaptive Tint & Global Menu**: Automatically adapts TopBar palette to the active window and surfaces native UIA / curated app menus.

### Bottom Dock & Live Previews
- **Fluid Spring Magnification**: Configurable icon size, magnification scale, pinned & running apps, custom separators, OLE Drag & Drop pinning from Desktop/Explorer, and an optional Windows Start button (with right-click Win+X power menu).
- **Live DWM Window Previews**: Hover running apps for real-time DWM thumbnails with inline media playback controls and one-click window switching.
- **Multi-Monitor & Fullscreen Game Aware**: Place Dock and TopBar on the Primary monitor, a specific monitor, or All monitors, with full Per-Monitor DPI v2 support and zero interference in fullscreen games.

### Spotlight, Launchpad & 10 Built-In PowerTools
- **Spotlight (`Alt + Space`)**: Instant launcher for installed apps, open windows, inline math calculator, web search, and GlassShell commands (Settings, Updates, Backup, **Report a Bug**, **Export Diagnostics**, Footprint).
- **Launchpad**: Fullscreen paginated app grid with live search, quick pinning, and click-empty-space dismissal.
- **10 Optional PowerTools (All OFF by Default = 0% Overhead)**:
  - **Always On Top**, **Awake** (prevent sleep), **Color Picker**, **Window Hopper**, **Plain Text Paste**, **Light Switch**, **Screen Ruler**, **FancyZones** window snapping, **Power Display** (DDC/CI brightness), and **Grab & Move**.

### Flagship Settings Center, Portable Backups & Transparency
- **13-Tab Inset Grouped Settings Center**: Live cross-category search bar, native spring transitions, live OS Dark/Light `WM_SETTINGCHANGE` sync, 8 accent presets, UI Density, Text Scale, Reduced Motion, and real **Performance Profiles** (`Low Resource` / `Balanced` / `High Quality`).
- **25 Languages + Full RTL Support**: Auto-detects OS language across English, Українська, Русский, العربية (RTL), Deutsch, Français, Español, 日本語, 한국어, 简体中文, 繁體中文, Polski, Türkçe, Italiano, Português (BR/PT), Nederlands, Čeština, Slovenčina, Magyar, Ελληνικά, Български, Svenska, Tiếng Việt, and ไทย.
- **Portable Backup & Restore**: Pure-Rust ZIP snapshots with CRC-32 verification, `%GLASSSHELL_DIR%` portable path normalization, category-selective restore, and automatic pre-update backups.
- **System Footprint Center**: Full transparency into every directory, file, and verified opt-in autostart registry entry (`HKCU\...\Run\GlassShell`) touched by GlassShell, plus granular cleanup and clean self-uninstall.
- **In-App GitHub Updater & Feedback Tools**: Checks `github.com/leqsiii/GlassShell/releases` over HTTPS (`Stable` / `Beta`), verifies **SHA-256** + **ECDSA P-256** manifest signatures, rolls back automatically on failure, and includes one-click **Report a Bug**, **Export Diagnostics (.zip)**, **Request Feature**, and **Discussions**.

---

## Portable Quick Start

1. Download `GlassShell-v1.0.0-Windows-x64-Portable.zip` from [GitHub Releases](https://github.com/leqsiii/GlassShell/releases).
2. Extract the ZIP into any writable folder (e.g. `D:\Apps\GlassShell\` or a USB drive).
3. Run `glass_shell.exe`.
4. GlassShell detects `portable.mode` (or a writable portable directory) and keeps all state self-contained:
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
5. Moving the entire folder to another drive or Windows machine preserves your layout and settings automatically.

---

## Default Hotkeys & CLI Utilities

| Shortcut | Action |
|---|---|
| `Alt + Space` | Open Spotlight search, calculator & quick commands |
| Right-click TopBar → **Customize Top Bar…** | Enter 3-Zone TopBar Drag & Drop Edit Mode (`Esc` to exit) |
| Click Tray Arrow (`<` / `>`) | Smoothly expand/collapse hidden System Tray icons |
| Right-click Dock Start icon | Open Windows Win+X Power User menu |
| PowerTools shortcuts | Configurable per-tool in **Settings → PowerTools** (disabled by default) |

### CLI Flags

| Command | Description |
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
| **CPU** | Any 64-bit x86_64 processor (**0% idle CPU** via kernel `GetMessageW` sleep) |
| **GPU** | Direct3D 11 (Feature Level 10.0+); automatic **D3D11 WARP** software fallback in VMs/RDP |
| **Privileges** | Standard user account — **no Administrator rights required** |

---

## Feedback, Bug Reports & Feature Requests

GlassShell `v1.0.0` is our first public release, and community feedback directly shapes what comes next!

- **Found a bug?** Open **Settings → Updates & About → Report a Bug** (or run `Report a Bug` in Spotlight) to open a pre-filled [GitHub Bug Report](https://github.com/leqsiii/GlassShell/issues/new?template=bug_report.yml). Click **Export Diagnostics (.zip)** to generate a privacy-redacted diagnostics archive (automatically highlighted in Explorer) that you can drag straight into your issue.
- **Have an idea or want to share your setup?** Submit a [Feature Request](https://github.com/leqsiii/GlassShell/issues/new?template=feature_request.yml) or join [GitHub Discussions](https://github.com/leqsiii/GlassShell/discussions).

---

## Built with Vibe-Coding & AI

In the spirit of full transparency: **GlassShell was created through iterative vibe-coding using [Google Antigravity](https://antigravity.google) powered by Gemini 4 Neon.**

Rather than treating AI-assisted development as an excuse for shortcuts, the project is engineered around strict architecture and safety guardrails:
- Explicit Rust & Win32 FFI safety rules (RAII handle/COM lifecycle management, `catch_unwind` across every `extern "system"` / COM boundary, crash-safe Taskbar & Work Area watchdog recovery, zero DLL injection).
- Zero-idle rendering discipline (Direct3D 11 / Direct2D / DirectComposition with bounded GPU caches and no background busy loops).
- An automated workspace test suite (`cargo test --workspace`) verifying config migration, ZIP backup/restore safety, i18n coverage across all 25 languages, cryptographic manifest parsing & CNG key verification, and UI search integrity.

---

## Signing & Security Status

We want to be completely transparent about code signing on `v1.0.0`:

- **Windows SmartScreen / Authenticode**: Official `glass_shell.exe` binaries do **not** currently carry a paid Authenticode code-signing certificate, so Windows Defender SmartScreen may show an *"Unknown publisher"* prompt on first launch. You can inspect the full source code here or build from source in minutes.
- **Cryptographic Update Verification (`SHA-256` + `ECDSA P-256`)**: Every official GitHub Release ships with `SHA256SUMS.txt`, `release-manifest.toml`, and a detached **ECDSA P-256** signature (`release-manifest.sig`). The built-in updater embeds the release public key and verifies both the archive `SHA-256` digest and the `ECDSA P-256` signature via native Windows CNG (`BCrypt`) over HTTPS before staging any update.
- **Zero Telemetry**: GlassShell collects zero analytics, crash uploads, or background tracking. Logs and diagnostics ZIPs automatically redact Windows usernames and tokens.

See [SECURITY.md](SECURITY.md) for our full security policy and vulnerability reporting instructions.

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

## Documentation

- [Changelog](CHANGELOG.md)
- [Architecture Overview](docs/ARCHITECTURE.md)
- [Portable Edition Guide](docs/PORTABLE_GUIDE.md)
- [Update System](docs/UPDATE_SYSTEM.md)
- [Backup, Restore & Safe Cleanup](docs/BACKUP_AND_CLEANUP.md)
- [Release Guide](docs/RELEASE_GUIDE.md)
- [Security Policy](SECURITY.md) & [Contributing](CONTRIBUTING.md)

## License

MIT License — see [LICENSE](LICENSE).
