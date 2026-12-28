<p align="center">
  <img src="assets/icon.svg" width="112" height="112" alt="GlassShell icon">
</p>

<h1 align="center">GlassShell</h1>

<p align="center">
  <b>A new desktop for Windows 10 and 11, made of liquid glass.</b><br>
  Top Bar, Dock, Start menu, widgets and search in one portable file, written in pure Rust.
</p>

<p align="center">
  <a href="https://github.com/leqsiii/GlassShell/releases"><img src="https://img.shields.io/github/v/release/leqsiii/GlassShell?label=Release&color=d6246e" alt="Latest release"></a>
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011%20x64-0078D6" alt="Windows 10 and 11, x64">
  <img src="https://img.shields.io/badge/Rust-100%25%20native-DEA584?logo=rust&logoColor=black" alt="Native Rust">
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-2ea44f" alt="MIT license"></a>
</p>

<p align="center">
  <a href="https://apps.microsoft.com/detail/9NSWXL6BFS6J"><b>Microsoft Store</b></a> ·
  <a href="https://github.com/leqsiii/GlassShell/releases"><b>Download</b></a> ·
  <a href="#a-quick-tour">Tour</a> ·
  <a href="#start-in-one-minute">Quick start</a> ·
  <a href="#shortcuts">Shortcuts</a> ·
  <a href="#safe-by-design">Safety</a> ·
  <a href="#build-it-yourself">Build</a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/hero-light.webp">
    <img src="docs/screenshots/hero-dark.webp" width="100%" alt="The GlassShell desktop: Top Bar, eleven glass widgets and the Dock">
  </picture>
</p>

<table align="center">
  <tr>
    <td align="center"><b>0.02%</b><br>CPU at idle</td>
    <td align="center"><b>30-40 MB</b><br>RAM at idle</td>
    <td align="center"><b>1 file</b><br>no installer</td>
    <td align="center"><b>25</b><br>languages</td>
    <td align="center"><b>0</b><br>telemetry</td>
  </tr>
</table>

GlassShell gives Windows a macOS-like layout with real blur, spring animations and one consistent look. There is **no Electron, no WebView, no DLL injection and no administrator rights**. Extract it and run it. If you change your mind, Settings can remove every trace of it.

## See it move

<p align="center">
  <img src="docs/screenshots/motion.webp" width="100%" alt="The Dock grows under the pointer, the Start menu opens, then the Glass Island opens">
</p>

Every movement is a spring that follows the refresh rate of your screen. You can interrupt it at any moment, and it respects Reduced Motion.

## A quick tour

### Start menu

<p align="center">
  <img src="docs/screenshots/start-menu.webp" width="100%" alt="The GlassShell Start menu in the dark and the light theme">
</p>

Pinned apps, recent files, all apps, your folders and power in one glass panel, with a single search over apps, settings and files. Open it from the Dock or with one tap on `Win`. If you prefer the Windows menu on that key, keep it. Thanks to [xCDZ4](https://github.com/xCDZ4/GlassShell/tree/cdz) for the idea.

### Top Bar and its panels

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/control-center.webp" alt="Control Center"></td>
    <td width="50%"><img src="docs/screenshots/glass-island.webp" alt="Glass Island"></td>
  </tr>
  <tr>
    <td valign="top"><b>Control Center.</b> Wi-Fi, Bluetooth, Night Light, brightness of every display, and sound with a mixer for each app.</td>
    <td valign="top"><b>Glass Island.</b> Music with synced lyrics (beta), app volume, a focus timer, notifications, a file shelf and your devices in one small place.</td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/weather.webp" alt="Weather panel"></td>
    <td><img src="docs/screenshots/media.webp" alt="Media panel with a visualizer"></td>
  </tr>
  <tr>
    <td valign="top"><b>Weather.</b> A 5-day forecast for several cities. No API key and no geolocation.</td>
    <td valign="top"><b>Media.</b> Works with 45+ players and browsers. The glass edge moves with the beat.</td>
  </tr>
</table>

### Dock with live previews

<p align="center">
  <img src="docs/screenshots/dock.webp" width="100%" alt="The Dock with magnified icons and live previews of three windows">
</p>

Icons grow under the pointer, and a running app shows its real windows. Pin apps with drag and drop, set the size and the wave, or let the Dock hide when a window needs the space. The light that follows the pointer comes as Halo, Fade or Off.

### Search, apps and windows

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/spotlight.webp" alt="Spotlight search"></td>
    <td width="50%"><img src="docs/screenshots/launchpad.webp" alt="Launchpad"></td>
  </tr>
  <tr>
    <td valign="top"><b>Spotlight</b>, <code>Alt + Space</code>. Apps, files, open windows, math, web search and clipboard history.</td>
    <td valign="top"><b>Launchpad.</b> All your apps on one screen, with pages and a search that forgives typos. Hide the ones you never use.</td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/window-switcher.webp" alt="Glass window switcher"></td>
    <td><img src="docs/screenshots/powertools.webp" alt="PowerTools page in Settings"></td>
  </tr>
  <tr>
    <td valign="top"><b>Glass Alt+Tab.</b> Live thumbnails and a Desktop tile. It stays out of the way of fullscreen games.</td>
    <td valign="top"><b>14 PowerTools.</b> Color picker, screen ruler, snap zones, Quick Look and more. A tool that is off costs nothing.</td>
  </tr>
</table>

### Your style, dark or light

<p align="center">
  <img src="docs/screenshots/themes.webp" width="100%" alt="The Appearance page of Settings in the dark and the light theme">
</p>

18 pages of settings, with a live preview where it helps. Choose the theme, the accent, the glass, the blur and the corner size, or let GlassShell follow Windows or a schedule. 18 wallpapers are included.

### 11 desktop widgets

**Clock** · **Calendar** · **Weather** · **Battery** · **Notes** · **Photos** · **Notifications** · **Media** · **Calculator** · **Smart Stack** · **Pinned Window**

Drag them anywhere and they snap to a grid. Battery also shows AirPods, Beats, Xbox gamepads and some 2.4 GHz mice, with the time left once it has seen enough of the discharge. Timers keep the right time in the background and survive a restart.

<details>
<summary><b>The full list of features</b></summary>

<br>

**Top Bar**
- Merges into maximized apps without a gap, follows the color of the active window and shows the app menu.
- Edit mode: drag items between the left, center and right zones.
- Expandable tray: hide icons under the arrow or keep them always visible.
- Calendar and Notification Center in one panel, with a history of Windows notifications.
- Notification banners in 5 positions, without registering a package or changing the system.
- 5-bar and 28-bar visualizers that stop using the CPU on silence or pause, with a switch for each place.
- Hold a dragged file on the right corner to minimize all windows and drop it on the desktop.
- Own projection menu for `Win + P`.
- Your own names for Bluetooth devices, and a pause when an AirPods or Beats bud comes out.

**Dock and several monitors**
- Correct app recognition, sharp Store app icons and no duplicate icons.
- Media controls in window previews.
- The wheel over an app's icon changes the volume of that app.
- The menu of an app opens its recent files.
- A Top Bar on every screen with its own layout, or one bar split over two screens.
- The Dock can follow the pointer from screen to screen.
- The part of the bottom edge that shows a hidden Dock can be a short strip in the center or the whole edge.
- Everything hides for fullscreen games.

**Widgets**
- Clock with 5 faces, a stopwatch and a timer. Notes with checklists and 5 colors. Photos as a local slideshow.
- Smart Stack: several widgets in one place. Switch them with the wheel.
- Pinned Window: a live preview of any window on the desktop.
- A gallery with live previews, and alignment guides for edges, centers and gaps.

**PowerTools**
- On by default: Glass Alt+Tab.
- Optional: Center Window, Always On Top, Awake, Color Picker, Window Hopper, Plain Text Paste, Light Switch, Screen Ruler, Window Snap Zones with the Spaces Grid editor, Power Display, Grab & Move, Clipboard History and Quick Look with offline text recognition.
- Clipboard History is encrypted with DPAPI, skips password managers and can pause for 5 minutes.
- Optional pointer motion blur (Settings → Animations): a soft trail behind the real pointer, which stays exact.

**Settings and data**
- One *Music* page for the visualizer, the glow to the beat and the lyrics.
- Search with `Ctrl + F`, a reset button for each section, and a color editor with a contrast check.
- Effects and caches follow the hardware by themselves: there are no quality profiles to choose from.
- High contrast and reduced transparency are supported.
- ZIP backups with a checksum, restore by category and an automatic backup before each update.

**25 languages, with full right-to-left support**

English, Українська, Русский, العربية, Deutsch, Français, Español, 日本語, 한국어, 简体中文, 繁體中文, Polski, Türkçe, Italiano, Português (Brasil), Português (Portugal), Nederlands, Čeština, Slovenčina, Magyar, Ελληνικά, Български, Svenska, Tiếng Việt, ไทย.

</details>

## Start in one minute

**Microsoft Store:** [get GlassShell](https://apps.microsoft.com/detail/9NSWXL6BFS6J). The Store signs the package and installs updates. A new version reaches the Store after Microsoft certifies it, so it can come a few days later than on GitHub.

**Portable:**

1. Download the file that ends in `Windows-x64-Portable.zip` from the [latest release](https://github.com/leqsiii/GlassShell/releases/latest).
2. Extract it into any folder you can write to, for example `D:\Apps\GlassShell\` or a USB stick.
3. Run `glass_shell.exe`.

> [!NOTE]
> Windows SmartScreen may show "Unknown publisher" on the first start, because the file has no paid certificate yet. The source code is open, and you can build the same program yourself.

Your settings live next to the program, so you can move the folder to another PC and keep everything.

<details>
<summary><b>What is inside the folder</b></summary>

```text
GlassShell/
├── glass_shell.exe
├── portable.mode
├── README.md, LICENSE, CHANGELOG.md, THIRD_PARTY_NOTICES.md
├── Wallpapers/        18 built-in wallpapers
├── Data/
│   ├── Config/        settings
│   ├── Backups/       ZIP backups
│   ├── Cache/
│   ├── Logs/          no user names or tokens inside
│   ├── Themes/
│   └── Profiles/
└── Updates/           downloaded updates and rollback
```

</details>

| | What you need |
|---|---|
| **System** | Windows 10 1809 (build 17763) or newer, or Windows 11, 64-bit. It looks best on Windows 11 23H2 and newer. |
| **Graphics** | Direct3D 11. In virtual machines and remote sessions it switches to software rendering. |
| **Rights** | A normal user account. |

Active audio visualizers add some CPU load. Turn them off in Settings if battery life matters most.

## Shortcuts

| Keys | What happens |
|---|---|
| `Win` | Start menu (you can change this in Settings) |
| `Alt + Space` | Spotlight |
| `Alt + Tab` | Glass window switcher |
| `Win + Ctrl + Alt + C` | Center the active window (optional) |
| Right-click the Top Bar | **Customize Top Bar…** |
| Right-click the Start icon in the Dock | Windows power user menu |
| Right-click a widget | Change, add, lock or remove widgets |

Shortcuts of the other tools are in **Settings → PowerTools**.

<details>
<summary><b>Command line</b></summary>

| Command | What it does |
|---|---|
| `glass_shell.exe --version` | Prints the version |
| `glass_shell.exe --check-portable` | Checks portable mode and prints the data paths |
| `glass_shell.exe --portable` | Forces portable mode |
| `glass_shell.exe --data-dir <path>` | Uses another data folder |
| `glass_shell.exe --export <backup.zip\|config.toml>` | Saves your settings |
| `glass_shell.exe --import <backup.zip\|config.toml>` | Loads saved settings |
| `glass_shell.exe --diagnostics <diagnostics.zip>` | Saves a report without your paths, app lists, places and launch arguments |
| `glass_shell.exe --uninstall` / `--uninstall-self` | Brings the Windows taskbar back and removes the data |

</details>

## Safe by design

- **Windows stays untouched.** Nothing is injected into `explorer.exe`. If GlassShell crashes, a separate watchdog process brings the taskbar and the work area back.
- **You see every trace.** Settings list each folder, file and autostart entry that GlassShell uses. Clean them one by one or remove everything.
- **Updates are signed.** The updater checks SHA-256 and an ECDSA P-256 signature before it touches a file. If something fails, the old version stays.
- **No telemetry.** No analytics and no crash uploads. Logs and reports hide user names and tokens. See [PRIVACY.md](PRIVACY.md) and [SECURITY.md](SECURITY.md).

## Build it yourself

You need Rust 1.75 or newer on Windows, with the `msvc` or the `gnu` toolchain.

```powershell
cargo build --release            # target\release\glass_shell.exe
cargo test --workspace           # more than 700 tests
./scripts/build-portable.ps1     # portable ZIP with checksums
```

| Guide | About |
|---|---|
| [ARCHITECTURE](docs/ARCHITECTURE.md) | 11 crates, rendering and threads |
| [DESIGN CODE](docs/DESIGN_CODE.md) | How to add a setting, a widget, a panel or a shortcut |
| [INTERFACE LOGIC](docs/INTERFACE_LOGIC.md) | How the Dock, the bar, the widgets, Settings and popups work together |
| [PORTABLE GUIDE](docs/PORTABLE_GUIDE.md) | Folder layout and moving to another PC |
| [BACKUP AND CLEANUP](docs/BACKUP_AND_CLEANUP.md) | Backups, traces and uninstall |
| [UPDATE SYSTEM](docs/UPDATE_SYSTEM.md) and [RELEASE GUIDE](docs/RELEASE_GUIDE.md) | Signed updates and releases |
| [CONTRIBUTING](CONTRIBUTING.md) and [CHANGELOG](CHANGELOG.md) | How to help and what changed |

**How it is made.** I am a solo developer, and I built GlassShell with the help of AI: **Gemini 4 Neon** (in [Google Antigravity](https://antigravity.google)) and **Claude Opus 5.6**. The work follows strict Rust and Win32 safety rules, lints without warnings and a full test suite.

## Tested on, and your feedback

I build and test GlassShell on my own laptop:

| Part | My test device |
|---|---|
| **Laptop** | Acer Predator Helios Neo 16 AI (PHN16-73) |
| **Processor** | Intel Core Ultra 9 275HX |
| **Graphics** | NVIDIA GeForce RTX 5070 Ti Laptop and Intel Graphics |
| **Memory** | 16 GB DDR5-6400 |
| **Screens** | 2560x1600 at 240 Hz, and an external 2560x1440 at 360 Hz |
| **System** | Windows 11 Home 26H2 (build 26300) |

Windows 10 and 60 Hz screens are not tested yet, and other hardware can behave differently, so **I will be glad to hear how it works on your device**. Bugs, wishes, small details that feel wrong: everything helps, and a short "works fine on my PC" is useful too.

- [Suggest a feature](https://github.com/leqsiii/GlassShell/issues/new?template=feature_request.yml)
- [Report a bug](https://github.com/leqsiii/GlassShell/issues/new?template=bug_report.yml), or use **Settings → Updates & About → Report a Bug**
- [Talk in Discussions](https://github.com/leqsiii/GlassShell/discussions)

The song in the screenshots is "Flow State" by [Punch Deck](https://soundcloud.com/punch-deck), CC BY 3.0. Weather data comes from [Open-Meteo](https://open-meteo.com).

If you like GlassShell, a ⭐ helps other people find it.

## Support the project

GlassShell is free. If you want to help, donate to the [monobank jar](https://send.monobank.ua/jar/3DTgzTonB5) (card `4874 1000 3710 7441`). The money goes to a digital signature for the program, and what is left goes to further development. A donation unlocks nothing.

## License

[MIT](LICENSE)
