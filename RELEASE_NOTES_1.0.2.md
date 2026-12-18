# GlassShell v1.0.2 — Release Notes

**Release date:** 2026-12-18  
**Package:** `GlassShell-v1.0.2-Windows-x64-Portable.zip`  
**Platform:** Windows 10 (1809+, Build 17763+) & Windows 11 (x64, Portable-first, zero installer, zero Electron, zero DLL injection)

---

## Highlights

GlassShell **v1.0.2** focuses on everyday reliability, Windows integration hygiene, community feedback polish, and smoother in-app updates:

- **Fixed Windows startup (Autostart) race conditions & false-positive checkbox states**
- **Reclaimed the dead 40–48 px bottom strip left by Explorer's hidden taskbar** (Reddit feedback!) + optional bottom space reservation for pinned Docks
- **Embedded native Win32 `RT_VERSION` + `RT_MANIFEST` PE metadata** to reduce Windows Defender `!ml` false-positive alerts
- **Fixed frozen update animations in Settings** and upgraded the startup update alert into a **clickable glass banner** that preloads the discovered release

---

## What's Fixed

### 1. Reliable Windows Startup (Autostart)
Previously, the Autostart checkbox only verified whether `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\GlassShell` existed — which caused it to look enabled even when Task Manager had disabled it, the folder had been moved, or the executable had been quarantined.

- Added `diagnose_autostart_status()` checking:
  - `HKCU\...\Explorer\StartupApproved\Run` (Task Manager enable/disable byte)
  - File existence on disk
  - Path match against the currently running `glass_shell.exe`
- Re-enabling Autostart now writes `"<exe>" --autostart` and re-enables `StartupApproved\Run`.
- On Windows login, GlassShell now waits cleanly for Explorer's real `Shell_TrayWnd` (`--autostart`: up to 15 s; fallback: up to 4 s; `< 0.1 ms` instant pass-through when Explorer is already running) before creating its tray proxy, registering AppBars, or hiding the taskbar.
- Clean uninstall now also removes `StartupApproved\Run\GlassShell`.
- Startup logs now report exact diagnostic warnings if Autostart is disabled in Task Manager, missing, or pointing to a different copy of GlassShell.

### 2. Zero Phantom Bottom Space (Community Feedback)
A Reddit tester reported that reserved space remained at the bottom of the screen even when the Dock only appeared on hover. The culprit was Explorer's own hidden taskbar keeping its AppBar reservation active.

- When GlassShell hides the Windows taskbar, it now temporarily enables `ABS_AUTOHIDE` (while keeping `SW_HIDE` + empty `HRGN` so Explorer's taskbar cannot pop up on hover), letting maximized windows use 100% of the screen height down to the bottom edge.
- The original `ABS_AUTOHIDE` state is saved both in memory and in the `--watchdog` crash-recovery file and restored automatically on exit, toggle-off, panic, session end, or Task Manager termination.
- Added **`Reserve bottom screen space`** (`dock.reserve_work_area`, default `true`) powered by `BottomAppBarGuard` (`ABE_BOTTOM`). It activates **only** when the Dock is genuinely pinned (`auto_hide = false` and `auto_hide_maximized = false`), reserving the Dock's exact resting height. In hover / smart-hide modes it stays inactive so maximized windows never jump or relayout on mouse hover.

### 3. Smooth Update Animations in Settings
- Fixed the frozen spinner during update checks (previously hardcoded to phase `0.8` with no active animation frame loop).
- Added spring-smoothed determinate progress bars and a sliding indeterminate bar when a server omits `Content-Length`.
- Added subtle critically damped entrance animation for the release notes card and status badge.
- Once an update finishes downloading and passes integrity checks, the panel shows a **Ready to install** badge and updates the primary action button to **Restart & Install**.
- Full **Reduced Motion** support and `0%` idle CPU sleep once animations settle.

---

## What's Added & Improved

### 4. Native Win32 PE Metadata & Application Manifest (Defender Hygiene)
- `crates/app/build.rs` now embeds spec-compliant Win32 `RT_VERSION` (`VS_VERSION_INFO`: `ProductName`, `CompanyName`, `FileDescription`, `FileVersion`, `ProductVersion`, `InternalName`, `OriginalFilename`, `LegalCopyright`, `Comments`) and `RT_MANIFEST` (`asInvoker`, Windows 10/11 `supportedOS`, `PerMonitorV2` DPI awareness, `longPathAware`) directly into `glass_shell.exe` without external tools (compatible with both GNU and MSVC toolchains).
- **Note on Windows Defender (`Trojan:Win32/Bearfoos.A!ml`):** `!ml` is a cloud machine-learning heuristic triggered on new unsigned desktop-shell executables (taskbar hiding, tray proxy, global hooks, autostart, auto-updater). Adding proper `VS_VERSION_INFO` and `RT_MANIFEST` removes a major missing-metadata signal; submitting each tagged release binary to [Microsoft Security Intelligence](https://www.microsoft.com/en-us/wdsi/filesubmission) as a false positive (and eventually Authenticode code signing) clears `!ml` warnings cleanly.

### 5. Clickable Startup Update Notification
- Replaced the brief 1.3-second click-through HUD pill with a macOS-style clickable notification banner anchored in the top-right corner of the primary display (top-left in RTL).
- Stays visible for 9 seconds, pauses auto-dismiss while hovered, frees its GPU surface immediately when dismissed/hidden, and opens **Settings → Updates & About** directly on click.
- Caches the discovered `ReleaseInfo` so Settings immediately shows the available version, release notes, and **Download & Install** button instead of starting in `Idle`.
- Retries startup update checks politely (`4 s` → `20 s` → `60 s`) if the network isn't ready yet right after Windows sign-in.

### 6. Full 25-Language Localization
Added translations across all 25 supported languages (including Arabic RTL) for:
- `upd.restart_install`
- `upd.view_update`
- `upd.ready`
- `dock_cfg.reserve_work_area`
- `dock_cfg.reserve_work_area_desc`

---

## Upgrade Notes

- **Portable upgrade:** Replace `glass_shell.exe` (or use the in-app updater). Your `Data/` folder, pinned Dock items, TopBar modules, themes, and widgets are preserved.
- **Autostart users:** If you moved GlassShell or previously enabled Autostart in v1.0.0/v1.0.1, toggle **Autostart** off and back on once in **Settings → General** to refresh the registry entry with `--autostart` and verify `StartupApproved\Run`.
- **Verification:** Each release includes `SHA256SUMS.txt`, `release-manifest.toml`, and (when signing secret is configured in CI) ECDSA P-256 `release-manifest.sig`.

---

## Known Notes / Next Steps

- Microsoft WDSI false-positive submission recommended after publishing the `v1.0.2` binary.
- Optional future enhancement: Authenticode signing via SignPath Foundation (open-source program) using the existing CI signing step in `.github/workflows/release.yml`.
