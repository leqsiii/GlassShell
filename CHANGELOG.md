# Changelog

All notable changes to GlassShell are documented in this file.

## [1.0.0] - 2026-12-06

### Added
- **Portable-First Architecture** (`glass_core::paths`): automatic `portable.mode` / writable directory detection, isolated `Data/{Config,Backups,Cache,Logs,Themes,Profiles}` and `Updates/` layout, `--portable`, `--data-dir`, `--check-portable`, `--version`, and `--diagnostics` CLI flags.
- **25-Language Localization Engine** (`glass_core::i18n`, `i18n_catalog`): support for Arabic (RTL), Bulgarian, Chinese (Simplified & Traditional), Czech, Dutch, English, French, German, Greek, Hungarian, Italian, Japanese, Korean, Polish, Portuguese (Brazil & Portugal), Russian, Slovak, Spanish, Swedish, Thai, Turkish, Ukrainian, and Vietnamese + OS auto-detection.
- **Unified Design System & Appearance** (`glass_gfx::theme`): shared `DesignTokens`, `ThemeMode` (`System` / `Dark` / `Light` with `WM_SETTINGCHANGE` live sync), 8 accent color presets, `UiDensity` (`Compact` / `Comfortable` / `Spacious`), and `TextScale`.
- **Real Performance Profiles & Hardware Adaptation**: `LowResource`, `Balanced`, and `HighQuality` profiles controlling Acrylic blur, live DWM previews, telemetry polling intervals, tray maintenance intervals, and icon cache capacity; `HardwareProfile` CPU/RAM/DXGI GPU/VRAM detection and optional D3D11 WARP fallback.
- **Redesigned 13-Tab Settings Center** (`glass_settings_ui`): live cross-category search bar, localized controls, General, Dock, Previews, TopBar, Appearance, Animations, Performance, Battery, PowerTools, Notifications & Privacy, Backup & Restore, System Footprint & Safe Cleanup, and Updates & About.
- **Portable ZIP Backup, Restore & Schema Migration** (`glass_core::backup`): pure-Rust PKZIP Store + CRC-32 archive export/import, portable path token normalization (`%GLASSSHELL_DIR%`, `%SystemRoot%`, etc.), category-selective restore, retention pruning, and schema v1/v2 -> v3 migration with pre-migration backups.
- **System Footprint Center & Safe Cleanup** (`glass_core::footprint`, `glass_win_shell::system_ops`): tracked ownership manifest (`manifest.toml`), granular cache/logs/updates cleanup, and verified registry-only cleanup with `.reg` backup before removal.
- **Redacted Diagnostics & Rolling Logger** (`glass_core::logging`, `diagnostics`): local rotating log (`Data/Logs/glass_shell.log`) and redacted diagnostics `.zip` export masking Windows usernames and tokens.
- **In-App GitHub Update Center** (`glass_core::updater`, `glass_win_shell::updater_win`): native WinHTTP HTTPS client, SemVer + `Stable`/`Beta` channel filtering, BCrypt SHA-256 verification against `SHA256SUMS.txt`, pre-update auto-backup, and staged portable self-updater with automatic rollback.
- **GitHub Ecosystem & Packaging**: MIT `LICENSE`, CI & Release GitHub Actions workflows, `scripts/build-portable.ps1`, issue/PR templates, and full English/Ukrainian documentation.

## [0.3.0] - 2026-12-05

### Added
- Initial 10-crate native Win32 + Direct3D11 + Direct2D + DirectComposition shell with Bottom Dock, Top Finder Bar, Spotlight, Launchpad, PowerTools, Control Center, and Settings UI.
