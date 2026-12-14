# GlassShell v1.0.0 Interactive Validation & Release Checklist

Use this checklist in a live desktop Windows 10 (1809+) / Windows 11 session before announcing a public production release.

## 1. Interactive Desktop GUI Checks

- [ ] **Dock**: icon launch, running dots, hover magnification wave, right-click pin/unpin & separators, drag-and-drop pinning, auto-hide (`Always`, `Maximized`, `Fullscreen`), Taskbar hide & restore on exit.
- [ ] **TopBar**: global/adaptive menu actions (`Ctrl+C`, `Ctrl+V`, etc.), clock & calendar click, keyboard layout switcher, battery indicator, microphone/audio/Bluetooth/Wi-Fi/Display flyouts, "Show Desktop" top-right strip.
- [ ] **Spotlight (`Alt+Space`)**: app search, calculator (`2+2*10`), open window switching, GlassShell commands (`settings`, `updates`, `backup`, `footprint`, `theme`, `uninstall`).
- [ ] **Launchpad**: app grid rendering, live search, pin/unpin to Dock & Launchpad.
- [ ] **Settings Center (All 13 Categories)**: verify every toggle, slider, pill button, and live search filter visibly updates behavior and persists across restart:
  - [ ] General, Dock, Previews, Top Bar, Appearance (Dark/Light/System + 8 accents + glass opacity/radius/scale), Animations (reduced motion + OS sync + speed), Performance Profiles (Low/Balanced/High + D3D11/WARP), Battery & Power, PowerTools, Notifications & Privacy, Backup & Restore, System Footprint, Updates & About.
- [ ] **25 UI Languages**: switch across representative scripts including `ar` (RTL), `zh-CN`, `ja`, `ko`, `th`, `el`, `de`, `fr`, `uk`, `en` — verify no unreadable clipping or overlap at 100%, 125%, and 150% Windows DPI scaling.
- [ ] **PowerTools Hotkeys**: Always On Top (`Win+Ctrl+T`), Color Picker (`Win+Shift+C`), Window Hopper (`Alt+\``), Plain Text Paste (`Win+Ctrl+Alt+V`), Screen Ruler (`Win+Shift+M`), FancyZones (`Win+Alt+Arrows/C/1-3`), Grab & Move (`Alt+LMB`), Awake, Light Switch, DDC/CI brightness.
- [ ] **Safe Exit & Watchdog**: normal quit + Ctrl+C / Task Manager termination restores Windows Taskbar & original WorkArea cleanly.

## 2. Live Runtime Performance Profiling

Run while GlassShell is active in a desktop session:
`powershell -ExecutionPolicy Bypass -File .\scripts\profile-runtime.ps1 -DurationSeconds 1800 -SampleIntervalSeconds 10`
- [ ] Record Idle CPU %, Hover/Animation CPU %, Startup Working Set RAM, RAM after 30 minutes (check for memory leak), GPU % and Dedicated VRAM MB.

## 3. Clean Machine & Real GitHub Update Lifecycle

- [ ] Test fresh Portable ZIP extraction on Windows 10 (1809+) and Windows 11 under a standard (non-admin) account, on a secondary drive (`D:\`), and inside a folder with spaces + non-English characters.
- [ ] Test `--data-dir` from a read-only folder (e.g. `C:\Program Files\GlassShell\`) and Backup/Restore roundtrip.
- [ ] Configure `RELEASE_SIGNING_PRIVATE_KEY_B64` (via `scripts/sign-manifest.ps1 -GenerateKeyPair`), test a pre-release `v1.0.1-beta.1` -> `v1.0.1` update check, download, ECDSA P-256 signature + SHA-256 verification, restart, and rollback simulation before marking `v1.0.0` production-ready.
