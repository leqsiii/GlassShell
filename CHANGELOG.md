# Changelog

All notable changes to GlassShell are documented in this file.

## [1.0.0] - 2026-12-15

### Added
- **Portable-First Native Architecture** (`glass_core::paths`, `glass_app`): single standalone `glass_shell.exe` written in pure Rust + Direct3D 11 + Direct2D + DirectComposition (zero Electron, zero DLL injection), automatic `portable.mode` detection, isolated `Data/{Config,Backups,Cache,Logs,Themes,Profiles}` and `Updates/` layout, plus `--portable`, `--data-dir`, `--check-portable`, `--version`, `--export`, `--import`, `--diagnostics`, and `--uninstall-self` CLI flags.
- **3-Zone TopBar Visual Drag & Drop Edit Mode** (`glass_topbar`, `glass_core::topbar_modules`, `glass_settings_ui`): interactive Left / Center / Right zone editing directly on the TopBar (`Customize Top Bar...`) and in Settings → Top Bar live preview with spring slot displacement, insertion markers, hidden/context module toggles, Reset/Done controls, and instant config persistence.
- **Smooth Bartender-Style System Tray** (`glass_topbar`, `glass_win_shell::tray_reader`): spring-animated expand/collapse width with opacity clip-mask reveal and 180° rotating chevron, drag-across-arrow and right-click (`Hide under Arrow` / `Always Show in TopBar`) icon management persisted by stable app identity, and zero-DLL-injection tray mirroring.
- **Apple-Style Control Center, Flyouts & Bottom Dock** (`glass_topbar`, `glass_dock`): spring-physics Dock magnification, configurable Start button (with Win+X menu), live DWM window previews with media controls, OLE Drag & Drop pinning, smart fullscreen game auto-hide, adaptive TopBar tinting, UIA/curated Global Menu, and flyouts for Control Center (Wi-Fi, Bluetooth, DDC/CI & WMI Brightness, Audio Mixer, Night Light, HDR), Media Player, Battery, Calendar, Weather, and Power Menu.
- **Spotlight, Launchpad & 10 Zero-Overhead PowerTools** (`glass_spotlight`, `glass_launchpad`, `glass_powertools`): `Alt + Space` Spotlight with app/window search, inline math calculator, web search, and quick commands (including Bug Report & Diagnostics ZIP); fullscreen Launchpad with live search and click-empty-area dismissal; and 10 optional PowerTools (all OFF by default).
- **Flagship 13-Tab Inset Grouped Settings Center** (`glass_settings_ui`): macOS-style inset grouped lists, live cross-category search, 25 UI languages (including Arabic RTL) with OS auto-detection, live `WM_SETTINGCHANGE` System/Dark/Light theme sync, 8 accent presets, Per-Monitor DPI v2 & explicit Dock/TopBar monitor selectors, real Performance Profiles (`Low Resource` / `Balanced` / `High Quality`), and D3D11 WARP fallback.
- **In-App GitHub Feedback & Signed Update Center** (`glass_core::meta`, `glass_core::updater`, `glass_win_shell::updater_win`, `glass_settings_ui`): one-click **Report a Bug** (pre-filled GitHub issue template with version & Windows build), **Export Diagnostics (.zip)** with automatic Explorer file reveal, **Request Feature** / **Discussions** links, Changelog & Release Notes viewer, and HTTPS GitHub Releases updater with **SHA-256** + **ECDSA P-256** (`BCrypt` CNG) manifest signature verification and rollback recovery.
- **Portable Backup, System Footprint Center & Crash-Safe Recovery** (`glass_core::backup`, `glass_core::footprint`, `glass_win_shell::watchdog`): pure-Rust PKZIP Store + CRC-32 snapshots with `%GLASSSHELL_DIR%` normalization, transparent `manifest.toml` ownership tracking, verified registry cleanup with `.reg` backup, and RAII + panic-hook + external `--watchdog` taskbar/work-area restoration.
- **GitHub Release & CI/CD Pipeline** (`.github/`): automated Windows CI (`fmt`, `check`, `clippy -D warnings`, `test`, secret scan, portable smoke build), tag-triggered `v*.*.*` Release workflow with automated ECDSA P-256 manifest signing, and structured Bug Report / Feature Request issue templates.

## [0.3.0] - 2026-12-05

### Added
- Initial 10-crate native Win32 + Direct3D11 + Direct2D + DirectComposition shell with Bottom Dock, Top Finder Bar, Spotlight, Launchpad, PowerTools, Control Center, and Settings UI.
