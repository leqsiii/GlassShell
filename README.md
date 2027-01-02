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
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011%20x64%20%7C%20ARM64-0078D6" alt="Windows 10 and 11, x64 and ARM64">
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
    <td align="center"><b>20-40 MB</b><br>RAM at idle</td>
    <td align="center"><b>1 file</b><br>no installer</td>
    <td align="center"><b>25</b><br>languages</td>
    <td align="center"><b>0</b><br>telemetry</td>
  </tr>
</table>

<p align="center"><sub>CPU and RAM are measured, not guessed: <a href="#what-it-costs-your-pc">see the full test</a>.</sub></p>

GlassShell gives Windows a macOS-like layout with real blur, spring animations and one consistent look. There is **no Electron, no WebView, no DLL injection and no administrator rights**. Extract it and run it. If you change your mind, Settings can remove every trace of it.

## See it move

<p align="center">
  <a href="https://www.youtube.com/watch?v=CSG8Qu339OQ"><img src="https://i.ytimg.com/vi/CSG8Qu339OQ/maxresdefault.jpg" width="100%" alt="Video: Is This Really Windows? Meet GlassShell 1.2"></a><br>
  <a href="https://www.youtube.com/watch?v=CSG8Qu339OQ"><b>▶ Watch the video on YouTube</b></a>
</p>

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

Icons grow under the pointer, and a running app shows its real windows. Pin apps with drag and drop, also from the Start menu, set the size and the wave, or let the Dock hide when a window needs the space. The light that follows the pointer comes as Halo, Fade or Off.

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
    <td><img src="docs/screenshots/snap-zones.webp" alt="Two windows side by side, placed with the snap hotkeys"></td>
  </tr>
  <tr>
    <td valign="top"><b>Glass Alt+Tab.</b> Live thumbnails and a Desktop tile. It stays out of the way of fullscreen games.</td>
    <td valign="top"><b>Snap zones</b>, <code>Win + Alt</code> and an arrow key. Halves, thirds, the center, or a grid you draw yourself.</td>
  </tr>
</table>

### 14 PowerTools

<p align="center">
  <img src="docs/screenshots/powertools.webp" width="100%" alt="The PowerTools page in Settings">
</p>

Small tools in the same place: Always On Top, Quick Look, Clipboard History and more. A tool that is off costs nothing.

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/color-picker.webp" alt="Color Picker over the cover of a song"></td>
    <td width="50%"><img src="docs/screenshots/screen-ruler.webp" alt="Screen Ruler measuring a widget"></td>
  </tr>
  <tr>
    <td valign="top"><b>Color Picker</b>, <code>Win + Shift + C</code>. Zooms in on the pixels and copies the color.</td>
    <td valign="top"><b>Screen Ruler</b>, <code>Win + Shift + M</code>. Hold the button and drag to measure anything on the screen.</td>
  </tr>
</table>

### Your style, dark or light

<p align="center">
  <img src="docs/screenshots/themes.webp" width="100%" alt="The Appearance page of Settings in the dark and the light theme">
</p>

18 pages of settings, with a live preview where it helps. Choose the theme, the accent, the glass, the blur and the corner size, or let GlassShell follow Windows or a schedule. 18 wallpapers are included.

### 11 desktop widgets

<p align="center">
  <img src="docs/screenshots/widget-gallery.webp" width="100%" alt="The widget gallery with a live preview of the weather widget">
</p>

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

## New in 1.2.3

- **From Start to the Dock:** drag an app out of Start onto the Dock, or choose "Pin to Dock" in its menu.
- **Notifications on `Win + N`:** the key opens the notifications of GlassShell. In fullscreen apps it stays with Windows.
- **Accent color from the wallpaper:** one switch next to the accent colors.
- **Tidier player and Glass Island:** no app pill above the title, one clean volume row in the player window, a quick player switch in the Glass Island, and a click on the cover opens the player.
- **Fixes for several screens:** the Dock that follows the pointer no longer freezes or makes windows flicker, and the Top Bar keeps its space on a second screen.

Everything else is in the [changelog](CHANGELOG.md).

## Start in one minute

**Microsoft Store:** [get GlassShell](https://apps.microsoft.com/detail/9NSWXL6BFS6J). The Store signs the package and installs updates. A new version reaches the Store after Microsoft certifies it, so it can come a few days later than on GitHub.

**Portable:**

1. From the [latest release](https://github.com/leqsiii/GlassShell/releases/latest), download the file that ends in `Windows-x64-Portable.zip`, or in `Windows-ARM64-Portable.zip` for a PC with an ARM64 processor, such as Snapdragon. Windows shows which one you have in Settings → System → About, "System type".
2. Extract it into any folder you can write to, for example `D:\Apps\GlassShell\` or a USB stick.
3. Run `glass_shell.exe`.

> [!NOTE]
> Windows SmartScreen may show "Unknown publisher" on the first start, because the file has no digital signature yet. A signature costs money, and I am [raising funds for it](#support-the-project). The source code is open, and you can build the same program yourself.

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

Audio visualizers and the pointer motion blur cost the most while they move ([numbers](#what-it-costs-your-pc)). Turn them off in Settings if battery life matters most.

## Shortcuts

| Keys | What happens |
|---|---|
| `Win` | Start menu (you can change this in Settings) |
| `Win + N` | Notifications of GlassShell, while it shows them itself |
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
cargo test --workspace           # more than 900 tests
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

## What it costs your PC

Nothing moves, nothing is drawn: at idle GlassShell sleeps. The load appears only while something is animated, and it goes away again.

| | Lowest | Highest |
|---|---|---|
| **CPU** | 0.01% | 2.9% for a second, 1.5% on average with everything moving |
| **RAM** | 11 MB | 117 MB while Start opens (156 MB in the worst run) |
| **GPU**, GlassShell itself | 0% | 23% |
| **GPU**, Windows drawing the glass | 0% | 57% |
| **Graphics memory** | 29 MB | 210 MB |

### At idle

| What is on | CPU | RAM | GPU |
|---|---|---|---|
| Only the Dock and the Top Bar | 0.01% | 11 MB | 0% |
| Dock, Top Bar, Glass Island and 11 widgets | 0.03% | 20 MB | 0.2% |
| The same with every visualizer, the pointer blur and 13 of 14 PowerTools | 0.02% | 20 MB | 0.2% |
| The same after all the tests below, music closed | 0.03% | 41 MB | 0.2% |

### With everything on, while music plays

<details>
<summary><b>17 situations, from a still desktop to everything at once</b></summary>

| What happens | CPU, average | CPU, peak | RAM, peak | GPU, GlassShell | GPU, Windows |
|---|---|---|---|---|---|
| Only the music and the visualizers | 0.5% | 0.9% | 43 MB | 10% | 10% |
| Fast pointer with the longest motion blur | 1.2% | 1.9% | 55 MB | 13% | 43% |
| Dock wave without a pause | 1.7% | 2.9% | 83 MB | 19% | 31% |
| Start | 0.8% | 2.7% | 117 MB | 10% | 43% |
| Spotlight search | 0.6% | 1.2% | 41 MB | 9% | 45% |
| Launchpad | 0.5% | 2.8% | 72 MB | 2% | 9% |
| Control Center | 0.4% | 1.5% | 38 MB | 6% | 8% |
| Weather | 0.6% | 1.8% | 30 MB | 10% | 34% |
| Glass Island | 0.9% | 1.6% | 37 MB | 14% | 44% |
| Settings | 0.8% | 1.6% | 38 MB | 13% | 19% |
| Widget gallery | 0.8% | 1.6% | 45 MB | 13% | 20% |
| Window previews | 0.7% | 1.6% | 31 MB | 13% | 16% |
| Snap zones | 0.6% | 1.0% | 27 MB | 11% | 9% |
| Color Picker | 0.5% | 1.0% | 32 MB | 10% | 13% |
| Screen Ruler | 0.4% | 0.9% | 33 MB | 10% | 15% |
| Window switcher | 0.5% | 0.8% | 36 MB | 9% | 18% |
| **Everything in turns, without a pause** | **1.5%** | **2.6%** | **108 MB** | **16%** | **36%** |

</details>

<details>
<summary><b>How it was measured</b></summary>

- A release build of the code that became 1.2, on the laptop below. It has a fix that 1.1.4 does not have: there, after some starts, the tray thread could keep about a quarter of one CPU core busy. A script moved the pointer, opened the panels and took a sample every second. The idle runs took 25-30 seconds each, the other ones 5-35 seconds.
- **CPU** is the share of the whole processor, as in Task Manager. This one has 24 threads, so 1% is about a quarter of one core. A processor with fewer cores shows a bigger number.
- **RAM** is the private working set, the "Memory" column of Task Manager, for GlassShell and its watchdog together. Windows can move unused memory out of it: the committed memory was 125-310 MB.
- **GPU** is the busiest engine of the integrated Intel Graphics, on a 2560x1600 screen at 240 Hz. Integrated graphics slow down when there is little to do, so the percent looks bigger than the real work.
- **Windows** in the GPU columns is `dwm.exe`, the part of Windows that puts all windows on the screen. It draws the blur, so its work belongs to the price of the glass. Without GlassShell it was 0% in the same test.
- Not measured: battery life, Windows 10, 60 Hz screens and games.

To check your own PC, start GlassShell and run this from the source folder:

```powershell
./scripts/profile-runtime.ps1 -DurationSeconds 60 -SampleIntervalSeconds 5
```

</details>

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
