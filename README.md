# GlassShell v1.0.0

A native, ultra-lightweight, **Portable-First** Windows 10/11 desktop customization shell written in Rust with **Direct3D 11 + Direct2D + DirectComposition** hardware rendering (60–360 Hz VSync) — zero Electron, zero external runtime dependencies, single standalone executable.

> **Repository**: https://github.com/leqsiii/GlassShell  
> **Primary Distribution**: Portable Windows x64 ZIP (`Download → Extract → Launch → Use`)  
> **Signing Status**: Binaries are currently **unsigned** (no Authenticode certificate). Every official release includes `SHA256SUMS.txt`, and the built-in updater verifies SHA-256 digests over HTTPS before staging updates.

---

## Key Features

- **Bottom Dock (`glass_dock`)**: Spring-physics icon magnification, pinned & running apps, custom separators, OLE Drag & Drop from Desktop, live DWM window previews with media controls, smart auto-hide in maximized/fullscreen apps, and right-click Win+X Start Menu.
- **Top Finder Bar (`glass_topbar`)**: Top screen `AppBar` work-area reservation, adaptive color matching active windows, UIA/smart Global Menu, safe Windows System Tray mirroring (zero DLL injection), live Media Player flyout with seek/artwork, Control Center (Wi-Fi, Bluetooth, Brightness DDC/CI & WMI, Volume, Night Light, HDR), Battery & Calendar flyouts.
- **Spotlight (`glass_spotlight`)**: Instant `Alt + Space` launcher for installed apps, open windows, inline math calculator, web search, and GlassShell quick commands (Settings, Updates, Backup, Diagnostics, Footprint).
- **Launchpad (`glass_launchpad`)**: Fullscreen paginated app grid with live search and pinning.
- **PowerTools (`glass_powertools`)**: 10 optional native utilities (all OFF by default, 0% overhead until enabled): Always On Top, Awake, Color Picker, Window Hopper, Plain Text Paste, Light Switch, Screen Ruler, FancyZones, Power Display (DDC/CI), and Grab & Move.
- **Redesigned Settings Center (`glass_settings_ui`)**:
  - Live cross-category search bar.
  - **25 UI Languages** + OS auto-detection (including English, Українська, Русский, عربي RTL, Deutsch, Français, Español, 日本語, 한국어, 简体中文, 繁體中文, Polski, Türkçe, and more).
  - Theme Mode (`System` / `Dark` / `Light`), 8 Accent Color presets, Acrylic blur, UI Density, Text Scale.
  - Real **Performance Profiles** (`Low Resource` / `Balanced` / `High Quality`), hardware acceleration toggle (D3D11 HW vs WARP fallback), and animation controls (`Reduced Motion`, OS reduced-motion sync, intensity).
  - **System Footprint Center** tracking GlassShell-owned directories, files, and verified opt-in registry entries (`HKCU\...\Run\GlassShell`), plus granular cleanup and safe uninstallation.
  - **Portable Backup & Restore**: versioned ZIP snapshots with CRC-32 verification, normalized portable path tokens (`%GLASSSHELL_DIR%`, `%SystemRoot%`, etc.), category-selective restore, retention limits, and automatic pre-update backups.
  - **In-App GitHub Update Center**: non-blocking HTTPS release checks (`api.github.com/repos/leqsiii/GlassShell/releases`), `Stable` / `Beta` channels, SemVer comparison, SHA-256 checksum verification, rollback backup on update failure, and update history.

---

## Portable Quick Start (Primary Method)

1. Download `GlassShell-v1.0.0-Windows-x64-Portable.zip` from [GitHub Releases](https://github.com/leqsiii/GlassShell/releases).
2. Extract the archive into any writable folder (e.g. `D:\Apps\GlassShell\` or a USB drive).
3. Run `glass_shell.exe`.
4. GlassShell detects `portable.mode` (or a writable portable folder) and automatically creates:
   ```text
   GlassShell/
   ├── glass_shell.exe
   ├── portable.mode
   ├── README.md
   ├── LICENSE
   ├── CHANGELOG.md
   ├── Data/
   │   ├── Config/        (config.toml, manifest.toml, update_history.toml)
   │   ├── Backups/       (portable ZIP configuration backups)
   │   ├── Cache/
   │   ├── Logs/          (rolling redacted glass_shell.log)
   │   ├── Themes/
   │   └── Profiles/
   └── Updates/           (downloaded update ZIPs, staging & rollback)
   ```
5. Moving the entire folder to another drive or Windows PC preserves all settings via portable path normalization.

---

## System Requirements

| Requirement | Details |
|---|---|
| **OS** | Windows 10 1809 (Build 17763) or newer / Windows 11 (64-bit x64) |
| **CPU** | Any 64-bit x86_64 processor (0% idle CPU via kernel `GetMessageW` sleep) |
| **GPU** | Direct3D 11 (Feature Level 10.0+); automatic **Direct3D 11 WARP** software fallback in VMs/RDP or when hardware acceleration is disabled |
| **Privileges** | Standard user account (no Administrator privileges required for normal use) |

---

## CLI Utilities

- `glass_shell.exe --version` — print application version.
- `glass_shell.exe --check-portable` — verify portable path resolution and print resolved `Data/` paths.
- `glass_shell.exe --portable` / `--data-dir <path>` — force portable mode or use a custom data directory.
- `glass_shell.exe --export <backup.zip|config.toml>` — export portable settings snapshot.
- `glass_shell.exe --import <backup.zip|config.toml>` — import & migrate settings snapshot.
- `glass_shell.exe --diagnostics <diagnostics.zip>` — export redacted diagnostics bundle.
- `glass_shell.exe --uninstall` / `--uninstall-self` — restore Windows Taskbar & Work Area, clean verified GlassShell registry entries, and remove GlassShell data.

---

## Building from Source

Requires Rust toolchain (`1.75+`, tested with `1.100.1`) on Windows (`x86_64-pc-windows-msvc` or `x86_64-pc-windows-gnu`):

```powershell
# Run all workspace unit tests
cargo test --workspace

# Build release binary + Portable ZIP + SHA256SUMS.txt
./scripts/build-portable.ps1
```

---

## Documentation

- [Architecture Overview](docs/ARCHITECTURE.md)
- [Portable Edition Guide](docs/PORTABLE_GUIDE.md)
- [Update System](docs/UPDATE_SYSTEM.md)
- [Backup, Restore & Safe Cleanup](docs/BACKUP_AND_CLEANUP.md)
- [First GitHub Publication Guide](docs/FIRST_GITHUB_PUBLICATION.md)
- [Release Guide](docs/RELEASE_GUIDE.md)
- [Security Policy](SECURITY.md) & [Contributing](CONTRIBUTING.md)

## License

MIT License — see [LICENSE](LICENSE).
