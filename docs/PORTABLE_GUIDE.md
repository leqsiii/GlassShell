# GlassShell Portable Edition Guide

Portable Edition is the primary official distribution of GlassShell (`GlassShell-v<version>-Windows-x64-Portable.zip`, and `-Windows-ARM64-Portable.zip` for ARM64 processors).

## Folder Structure

```text
GlassShell/
├── glass_shell.exe
├── portable.mode
├── README.md
├── LICENSE
├── CHANGELOG.md
├── Wallpapers/
├── Data/
│   ├── PORTABLE_DATA.txt
│   ├── Config/
│   │   ├── config.toml
│   │   ├── config.bak.toml
│   │   ├── manifest.toml
│   │   └── update_history.toml
│   ├── Backups/
│   ├── Cache/
│   ├── Logs/
│   ├── Themes/
│   └── Profiles/
└── Updates/
```

## Portable Mode Detection

1. `--data-dir <path>` CLI flag overrides the data folder if writable.
2. `--portable` CLI flag or presence of `portable.mode` next to `glass_shell.exe` forces Portable Mode (`<exe_dir>\Data`).
3. If `<exe_dir>` is writable and no legacy `%APPDATA%\GlassShell\config.toml` exists, Portable Mode is used automatically.
4. If `<exe_dir>` is read-only (for example inside `Program Files`), GlassShell surfaces the read-only condition in Settings (`General`) and avoids silently scattering files without visibility.

## Moving Across Drives or Computers

1. Close GlassShell cleanly (`Quit` from Dock/TopBar menu).
2. Copy the entire `GlassShell/` folder to a USB drive, another drive letter, or another Windows 10/11 PC.
3. Launch `glass_shell.exe`: normalized tokens (`%GLASSSHELL_DIR%`, `%SystemRoot%`, `%ProgramFiles%`, `%USERPROFILE%`) resolve automatically on the destination computer.
