# GlassShell OS v2.2: Canonical Design System (`DESIGN.md`, Final)

> Single source of truth for **GlassShell** (Rust + Direct3D 11 + Direct2D + DirectComposition, portable single `glass_shell.exe`, `0% idle CPU`, idle RAM target `40-60 MB`, hard cap `<= 100 MB`).
> Native GPU Fluidity: `RoundedBlurBackdrop` on Windows 11 23H2/24H2+, clipped glass fallback on Windows 10 1809+, `60-360 Hz` VSync analytical springs, zero idle polling.
> References: `GlassShell_DesignSystem_v2.html` (`01`-`09`), `ColorEditor_Prototype.html`, `tokens.css`, `sheets_fixed/01.html`-`09.html`, [`MOTION.md`](MOTION.md), [`PLATFORM.md`](PLATFORM.md).

**How to read this file.** This is the **approved canon** (decisions D1-D7 accepted 2026-12-22). **`Planned`** means described but not implemented. Mockups and `tokens.css` are local files (not in git) and only references, not runtime inputs: Rust does not read them.

---

## 1. Core Principles
1. **Achromatic Neutral Crystal Glass**: Dark base `#1A1A1C` (`26,26,28`): zero cold-navy SaaS tint. Light base `#F5F6F8` (`245,246,248`), dark ink `#0C0E12`. All interior color comes from refracted wallpaper/windows (unless user opts into `Glass Tint Strength 1-15%`).
2. **Single-Layer Discipline**: One glass shell per popover/window/widget/DWM preview. Zero nested box-in-box borders; divide sections with spacing (`12-16 DIP`) and `1.0 DIP` hairlines.
3. **Zero Dead/Redundant Controls**: Every setting has ONE home and zero impossible toggle combinations.
4. **One Primary CTA Rule**: Max **ONE** solid accent button per window/card/toolbar. Selected choices use **22% soft accent tint + 50% accent rim**.

---

## 2. Materials, Transparency & Surface Roles
Settings (`appearance`): `theme_mode` (`System | Light | Dark | Schedule`), `glass_preset` (`Clear | Balanced | Tinted | Custom`, coupled 1:1 with `glass_opacity`), `chromatic_edge` (`Off | Subtle | Prism`), `glass_tint_strength` (`0.0..=0.15`, default `0.0`), `corner_style` (`Sharp 0.35× | Balanced 0.72× | macOS 1.00× | Liquid 1.18×`), collapsed `advanced_geometry` (`ecosystem_roundness`, `sync_dock_corners`, `dock_corner_radius`), `text_scale`.

| `SurfaceRole` | Modules | Dark `#1A1A1C` (`Clear→Balanced→Tinted`) | Light `#F5F6F8` (`Clear→Balanced→Tinted`) | Blur |
|---|---|---|---|---|
| `DesktopChrome` | Dock, Desktop Top Bar | `0.24 → 0.44 → 0.68` | `0.32 → 0.44 → 0.64` | `28 DIP` |
| `DesktopWidget` | All 11 Desktop Widgets | `0.36 → 0.54 → 0.72` | `0.38 → 0.50 → 0.72` | `34 DIP` |
| `FloatingPopover` | Control Center, Flyouts, Island, Media, Weather, Calendar/Notifications, Spotlight, Alt+Tab, Menus, DWM Previews, Color Editor | `0.36 → 0.58 → 0.76` | `0.30 → 0.40 → 0.64` | `36 DIP` |
| `WindowSidebar` | Widget Gallery Sidebar | `0.54 → 0.64 → 0.78` | `0.54 → 0.67 → 0.80` | `36 DIP` |
| `ReadingPane` | Quick Look | `0.68 → 0.78 → 0.88` | `0.60 → 0.74 → 0.86` | `40 DIP` |
| `ModalSheet` | Power menu, dimming behind a sheet. The sheets themselves are opaque (see below) | `0.84 → 0.88 → 0.92` + **Scrim `rgba(0,0,0,0.45)`** | `0.72 → 0.84 → 0.92` + **Scrim `rgba(12,14,18,0.28)`** | `44 DIP` |

Source: `SurfaceRole::alpha` / `blur_dip` / `modal_scrim_rgba` (`core/src/design.rs`). **Light is Dark-Parity (D7, shipped 2026-12-22)**: as clear as dark glass. The middle value is `Balanced` (default); `Custom` interpolates the same curve. Earlier light values (`.62-.96`) are superseded.

`DesignTokens` (`gfx/src/theme.rs`) takes its glass alpha from these roles: `bg` = popover, `surface_glass` = popover, `surface_elevated` = sidebar tier (dark) / popover (light); High Contrast, Reduced Transparency and blur-off stay near-solid. `EffectTokens.blur_sigma = 26` is still outside the per-role blur ladder.

**Light glass has vibrance** (approved 2026-12-22): every Win11 composition backdrop in the light appearance saturates what it blurs `×1.7`; dark glass stays at `1.0`. Win10 / DWM fallback blur has no vibrance. Source: `LIGHT_VIBRANCE` (`core/src/design.rs`), `set_dark` (`gfx/src/composition_blur.rs`).

**Light shell glass is as clear as the Dock** (approved 2026-12-22; overrides the Light column of the table above for `DesktopChrome`, `DesktopWidget`, `FloatingPopover`): these roles fill `0.06 → 0.12 → 0.40` (`light_glass_alpha`). Text stays readable by the appearance following what is behind: popovers sample the screen before showing and raise density only up to `.24` (`LIGHT_ADAPTIVE_CEILING`); a light theme turns dark when the backdrop luminance midpoint is below `.28`, and such flipped popovers stay clear (`.30`, `FLIPPED_DARK_ALPHA`) and get denser only over a partly bright backdrop, like any dark popover; popovers also turn dark when any zone behind them is below `.10`. The Dock separator is an etched pair of `1 DIP` lines (black `.38`, white `.34`), never doubled. Secondary ink is `.96` light / `.84` dark; the Top Bar and widgets judge the wallpaper patch under them (`backdrop_luma::judge_region`, Fill placement, first monitor's picture). Settings, sheets, Spotlight and Launchpad do not adapt.

**Settings and every dialog are opaque (Settings 2026-12-22, dialogs 2026-12-28).** Settings, its sheets, About, What's New, the first run, questions, the color editor, the timer, the notes and the widget gallery use `DesignTokens::solid_window`: neutral greys laid out like macOS System Settings, no blur, sheen, rims or cursor light, whatever the user's glass settings are. Greys (`SOLID_WINDOW_*` in `core/src/design.rs`), sidebar / pane / card / sheet: dark `43 / 32 / 43 / 48`, light `232 / 243 / 255 / 246`. Cards are flat with a hairline edge and no shadow. The sidebar has a coloured icon tile per page (`icon_tile`), gaps instead of group headings, and a solid accent selection with a white label. A row's title and description are one block centered in the row (`text_pair_rects`). High Contrast keeps the system colours.

**Live previews** are miniature desktops: a wallpaper (`PREVIEW_WALLPAPER_*`), app tiles with glyphs, windows with content. Only they use the shell's real glass tokens (`PageCtx::glass`), so a glass setting shows its effect there. Every label in a preview is localized.

**Window glass (Quick Look).** Windows never change appearance with the backdrop, so their light roles keep the table values: dark ink reaches 4.5:1 even over black (unit test in `core/src/design.rs`). The denser fill is paid back with vibrance: `×2.0` light, `×1.35` dark (`set_window_dark`). Fill through `DesignTokens::window_glass`. A bar, drawer or sheet floating inside a window replaces the pixels under it (`fill_glass_cutout`), so it shows the blurred desktop and never the text it covers.

**Sheen.** Cards, buttons, selected pills, toggles, search fields and floating bars carry light from above (`draw_glass_sheen`): a glow fading within `44 DIP` / 62% of the height plus a `1 DIP` catchlight under the top edge; solid accent fills take a weaker one. A pressed button loses it. Hovered controls get the pointer-tracked rim (`draw_hover_glint`) when the surface reports a pointer (`GfxSurface::set_pointer`; Settings only today). Off with High Contrast or blur disabled; the moving rim also off with Reduced Motion.

### Light layering
| Layer | Value |
|---|---|
| Shell (bar, popover, panel) | role alpha above, `#F5F6F8` over blur |
| Card / pill inside a shell | white `.24` + ink `.08` hairline (composite with popover `.51 / .60 / .77`) |
| Top specular edge | white `.60` |
| Text primary / secondary | ink `.96` / a lighter ink `.96` |
| Accent button | solid accent + white specular rim, `1 DIP` |

The white card layer applies only while blur is active; blur-off, Reduced Transparency and High Contrast keep the previous near-solid values.

**Appearance follows the backdrop:** one reading before the window shows. A light theme over a uniformly dark backdrop (luminance midpoint below `.28`) takes the dark appearance; a dark theme over a uniformly light one (above `.60`) takes the light one (`core::adaptive_is_dark`, `DesignTokens::sampled`). Mixed backdrops keep the theme and rely on density. Popovers, menus, banners, toasts, indicator, island, Dock preview and the Start menu (whose light fill is the denser `ModalSheet` window glass); not the TopBar (Chameleon), Dock, Launchpad, Spotlight or Settings. Off with blur disabled or High Contrast. **Tray tooltips** follow the theme instead: near-solid fill (`.90` dark / `.94` light), `R_COMPACT`, shown at once.

**Light popover (2026-12-22):** thinner glass (`.40` balanced), heavier ink and brighter cards, in the spirit of visionOS. The contrast table below predates it (popover `.48`, ink `.92/.80`).

### Contrast (computed, not measured on screen): primary / secondary / secondary on card
| Surface | black | navy | mid grey | light |
|---|---|---|---|---|
| Popover `.48` | 4.0 / 3.5 / 5.0 | 5.2 / 4.4 / 5.8 | 8.7 / 6.7 / 7.6 | 14.1 / 9.7 / 10.0 |
| Popover Clear `.36` | 2.6 / 2.4 / 3.9 | 3.8 / 3.3 / 4.8 | 7.5 / 5.9 / 7.0 | 14.0 / 9.6 / 9.9 |
| Bar `.44` | 3.5 / 3.1 / 4.6 | 4.7 / 4.0 / 5.5 | 8.3 / 6.4 / 7.4 | 14.1 / 9.7 / 9.9 |
| Sidebar `.54` | 4.8 / 4.1 / 5.5 | 6.1 / 5.0 / 6.3 | 9.3 / 7.1 / 7.9 | 14.2 / 9.8 / 10.0 |
| Reading `.70` | 7.6 / 6.0 / 7.1 | 8.7 / 6.7 / 7.6 | 11.1 / 8.1 / 8.7 | 14.5 / 9.9 / 10.1 |

**Adaptive density (F1).** A popover, banner, pill or Island card reads the screen under its own rectangle once, before it is shown (`gfx::backdrop_luma`: 4×3 zones, worst p25 for light, worst p75 for dark; no timers). `FloatingPopover` alpha is then raised only as far as secondary ink needs for 4.5:1 (`core::adaptive_popover_alpha`), capped at light `.24` / dark `.80`; light aims at `5.0:1` with secondary ink `.86`; over a backdrop that needs nothing the role value stays. A failed reading keeps the role value. While the surface stays open the reading only grows: a panel that gets taller adds the strip it is about to cover (`DesignTokens::grow_over`), and never changes its appearance.

**Panel glass.** Control Center and the Top Bar flyouts are clearer at rest than other popovers: the role alpha squared (`DesignTokens::panel_glass`, dark Balanced `.34`). Over a backdrop where text needs more, both reach the same density.

**Light layers.** `FloatingPopover` light base is `#F7F9FD` (the other roles keep `#F5F6F8`). Chips, idle tiles, round buttons and icon wells are frosted white (`.62`, hover `.85`) with an ink `.08` hairline and a specular top, never an ink wash (`DesignTokens::frosted`, `gfx::draw_frost_edge`). Light status colours are deep tones that reach `4.5:1` on light glass over a backdrop of sRGB 80% or lighter, not over the darkest adapted glass: success `#0C6436`, warning `#804700`, danger `#B01E28`.

**Light shadows are a rim.** Light glass is thin enough to show a filled shadow through itself as a grey veil, so in light an ambient shadow is only a `1.2 DIP` rim outside the body (`gfx::theme::draw_ambient_shadow`). Dark and blur-off keep the filled shadow under the body.

**Light weather icons.** Dark ink means a light surface: the cloud turns slate `#5C7091`, the sun amber `#F28C05`, rain `#0D66E0` (`WEATHER_*_ON_LIGHT`). One set for the bar, the flyout and the widgets.

**Light rows and cards.** Notification cards, the selected Spotlight row, keycaps and the empty cover are frosted white, never an accent or ink wash. Inactive window dots use `SPLIT_LIGHT`: white ones vanish on light glass.

**Light Media Flyout.** No beat rim around the panel (dark keeps it): a specular and hairline edge as on the other panels, visualizer colour only in the equalizer and progress bar. Compact sliders in light (here, Sound, Display) take an accent fill on a pale hairlined track; source chip and Play/Pause are frosted; metadata takes ink `.80`.

**Concentric radii.** `outer = inner + padding` (`core::concentric_radius`). In the `28` shell: Control Center tiles `16` (pad 12), calendar notification cards `14` (pad 14), Island list cards, shelf rows and quick actions `12` (pad 16).

**Known gap.** The table above is the unadapted role alpha. The light **bar** over dark wallpapers is still below AA: it switches ink only when it samples a maximized window's colour (`topbar/src/bar.rs`, `resolve_chameleon_topbar_palette`). Menu and tooltip fills keep their own extra floors.

Hairlines (`1.0 DIP` pixel-snapped): `HAIRLINE_DARK = white 7%`, `HAIRLINE_LIGHT = ink 8%`, `SPLIT_DARK = white 12%`, `SPLIT_LIGHT = ink 14%`.

---

## 3. Optical Chromatic Rim Physics (Outer Bevel Only)
1. **Ambient Idle (`Subtle` default)**: `Off` = white specular (`0.34→0.06→0.04→0.14`). `Subtle` = 5-stop catchlight (`cyan 0.24 → white 0.30 → sides 0.08 → rose 0.22 → warm 0.16`). `Prism` = `+35%` alpha + optional D3D11 SDF edge shader (`±1.5px` R/G/B strictly inside `4px` rim): **`Planned`**: no HLSL/pixel shader exists in `crates/`; today `Prism` is D2D only. Auto-degrades to D2D on Battery Saver / High Contrast / Reduced Motion.
2. **Cursor-Tracked Prism (Hover & Dock Rim)**: Localized `±55°` flare at `(mx, my)` (`cyan 0.56 → white 0.85 → rose-gold 0.54`) + inner bloom (`white 0.14`), `220ms` decay. On a round button the flare turns around the edge toward the pointer; on pills and cards it slides along the nearest side.
3. **Beat-Reactive Media Rim (`media.visualizer_beat_border`)**: Strictly on active media containers (`Compact Media Island`, `Glass Island Home`, `Full Media Popover`, `Now Playing Widget`). Uses `Visualizer Palette` (`Album Art | Accent | Custom RGB Duo`).

---

## 4. Dynamic Accent, Apple-Style RGB Color Editor & 4-Tone Badges
- 9 swatches, Malina first (+ `AutoWindows`) + 10th rainbow-ring **`+` (`Custom...`)** opening **`Color Editor` (`R_POPOVER = 24 DIP`)**: 2D S/V canvas (`12 DIP`), Hue capsule, `RGB | HSL | HEX`, reused PowerTool **Eyedropper**, live **WCAG contrast pill** (`accent_ink`), 5 **Recent** colors, optional `Glass Tint Strength (0-15%)`, `Visualizer Palette`.
- Canonical Rose Pink: `#FF375F`.
- **Default accent** (D1): Malina `#D61F69` (`default_accent_color` in `core/src/config.rs`). White on it and it on light surfaces ≥ 4.5:1, on the dark base ≥ 3:1.
- **Semantic colors** (D2, as shipped):

| Token | Dark | Light |
|---|---|---|
| success | `#2EC773` | `#0C6436` |
| warning | `#F5AD2E` | `#804700` |
| danger | `#EB3D42` | `#B01E28` |
- **Keyboard Focus Ring (`:focus-visible` only)**: `2.0 DIP` outer `accent @ 75%`, `2 DIP` offset.

---

## 5. Typography & Ink Floors (`DirectWrite`)
- `Segoe UI Variable` (`Display/Text/Small`, fallback `Segoe UI`) + `Cascadia Mono` / `JetBrains Mono` (keycaps, `#HEX`, paths).
- Mandatory **`tnum`** on all clocks, `%`, timers, dimensions, readouts, calendar dates, calculator digits, and sizes.
- Scale (`T_*` in `core/src/design.rs`, `× text_scale`): `Display 20 (600)` · `Page 18 (600)` · `Title 15 (600)` · `Body 13 (400/500)` · `Secondary 12` · `Caption 11`. Nothing below `11`. The Dock keeps its own sizes.
- Ink Floors: Dark `94/68/48%` · Light `96/86%` (only the `94` / `68` tiers exist as tokens: `text`, `muted`; the tertiary tier is `Planned`) · Clear Glass text drop shadow `0 1px 4px rgba(0,0,0,0.48)`.

---

## 6. 5-Tier Concentric Radii (`macOS` @ `100%`)
`concentric_radius(outer, inset) = (outer - inset).max(6.0)` (`core/src/design.rs`)

**One ladder (D4): the `R_*` values below**: window `20`, popover `24`: everywhere, `RadiiTokens` included. A small capsule uses half its height, never the `999` token (Direct2D draws it as an ellipse).

Also in `gfx/src/theme.rs`: spacing `4/8/12/16/24`, icons `14/16/20`, row heights `48/32`, popover widths `264/312/348`, sidebar `236`; `shadow_opacity` `.22` dark / `.12` light; `hover_alpha` `.10` / `.07`; focus ring `2.0` (`2.5` in High Contrast).
- `R_HERO = 28 DIP` (`pad 12-14 → 14-16`): `Control Center`, `Glass Island` (all 5 tabs), `Calendar + Notifications`, `Alt+Tab Live Grid`
- `R_POPOVER = 24 DIP` (`pad 12 → 12`): `Wi-Fi`/`Ethernet`, `Bluetooth`, `Battery`, `Project`, `Sound`, `Weather`, `Media Popover`, `Spotlight`, `Color Editor`, **All 10 Modal Sheets** (incl. `Power` tiles `12 DIP`)
- `R_WIDGET = 22 DIP` (`pad 12 → 10`): All 11 `Desktop Widgets`, `Incoming Toast`
- `R_WINDOW = 20 DIP` (`pad 10 → 10`): Traffic-light windows (`Settings`, `About This PC`, `Quick Look`, `Widget Gallery`, `Widget Inspector`), `System Menu`
- `R_COMPACT = 18 DIP` (`pad 8 → 10`): `Live DWM Preview`, floating toolbars
- `R_CAPSULE = 999 DIP` · `R_KEYCAP = 6 DIP` · Uniform icon stroke `1.5 DIP` (`1.35 DIP` under `14 DIP`, `0.123 × size` under `11 DIP`, `0.075 × size` over `20 DIP`: `icon_stroke`), `Round` cap/join, icons only from `gfx` (`icons_vec`, `weather_icon`), never font characters, hollow-center Settings cog `⚙`.

---

## 7. Core Shell Components & Settings Cleanup
- **Chameleon Top Bar (`01`)**: Strictly borderless edge-to-edge; **`Top Bar Style`: `Glass | Adaptive Glass | Solid Seamless`**; `'Show Desktop' Corner Strip` (a dragged file resting on it minimizes all windows); single seamless `Media Pill`.
- **Floating Dock (`09`, User Baseline)**: Real colorful native icons, parabolic magnification, one mark under a running app (small faint dot = minimized, dot = open, accent capsule = in front; no glow, `STATE_MARK_*`), Liquid Glass tooltip, cursor-tracked top prism rim.
- **Page dots**: as in Launchpad everywhere (`StateMark::page` + `draw_state_mark`, `PAGE_MARK_*`: Control Center, Launchpad, Start Menu, Smart Stack): faint text-colored dot = another page, bright capsule = the page on screen. The Dock mark and the window previews are the same shape and motion at `STATE_MARK_SCALE`, with the accent color. Dots that carry a status (microphone, unread, connected) stay round and keep their status color.
- **Traffic Lights (Windows Only)**: Resizable (`Settings`, `Quick Look`) = 3 active dots; Fixed-utility (`About This PC`, `Widget Gallery`, `Widget Inspector`) = 1 red + 2 dimmed glass dots.
- **2 Sliders**: `Hero Spatial` (`36 DIP` flush-capsule white fill, icon left, `%` outside right) & `Compact Precision` (`6 DIP` track, `14 DIP` thumb).
- **Control Center (`03`)**: Single-layer Win11 layout (`Now Playing` top `‹ ›` → 3×2 split/single tiles + `• ·` → symmetric `65% [🖥 >]` DDC/CI & `40% [🎚 >]` WASAPI → footer `[🔋 80%]` [hidden on Desktop PCs!] + `✎` `⏻` `⚙`).
- **Audio Visualizers (`06`)**: Vertically centered symmetric capsules (`audio_viz.rs`). Micro (5 bars → 5 static dots on pause). Full (28 bars, **100% inner card width**, calm Hanning curve).
- **Widget Studio (`07`)**: Live-preview `Widget Gallery` (all 11 categories, supported sizes only, drag-to-desktop), `Widget Inspector` (`Display: Single | All Saved`, inline city search, `Remove` + ONE `Done`), `Desktop Edit Mode` (content at `86%` and inert, `−` badge, corner resize handle, toolbar `Snap | + Add · Clear all · Done`; the widget follows the pointer, a frame shows its slot, it never lands on a neighbour), `Smart Stack` drag-merge, 31-day Calendar, 5×4 Dark & Light Calculator (`C ⌫ % ÷`, `0 . =`).
- **Settings rows** (code: `settings_ui/tabs.rs`, `tabs/minis.rs`):
  - One topic, one page. A setting is never on two pages. A row that cannot work now (for example, a delay of a Dock that never hides) is not shown.
  - Every row has the same height: name first, control at the end. Name: 1 to 4 words. A description is added only when the name is not enough: 3 to 6 words, no technical terms.
  - On or off: switch. A number: slider on the row. Up to 4 short choices: segments. More, or they do not fit: list (`group_choice_row` decides by itself). A choice about the look: tiles with pictures (`group_tiles_row`).
  - The preview stays at the top while the page scrolls and shows the draft before Apply. Tools have a small picture at the start of the row (`draw_tool_lead`).
  - The reset button of a page changes only what is on that page.
- **Clean Settings Rules**: Borderless `● All settings active` in sidebar bottom (`+64px` room); per-tab `↺` reset icon; `Ctrl+F` EN/RU fuzzy search; `General` always-on Watchdog (toggle removed) & lean `Desktop Widgets` row; `Dock Visibility` (`Always Show | Hide Over Maximized | Auto-Hide`); `Top Bar` drag-only `⋮⋮` & deduplicated visualizer toggles; `Appearance` collapsed `Advanced Geometry ⌄` + `Theme Mode → Schedule`; global `Keep Awake` state; `Notifications` auto-suppresses track toast when Island plays + collapsed `Developer & Diagnostics ⌄`; `Backup` shows `Restore Scope` only inside Restore sheet; `System Footprint` drops `[Owned]` noise + shows `Remove Autostart` inline only when active.

---

## 8. Unified Modal Sheet Family (`R_POPOVER = 24 DIP`, opaque per §2, `45%` dark Scrim)
Every modal dialog shares ONE chrome, ONE padding grid, max ONE solid Primary CTA (balanced width, never awkward 500px slabs unless narrow mobile-like card!), and clean `Esc` dismissal:
1. **`Welcome / Smart Setup`** (`Setup Preset...`): GlassShell emblem + device pill (`Laptop | Desktop PC | Handheld | Multi-Monitor`) + live hardware & backend caption (`Windows 11 · RoundedBlurBackdrop · 360 Hz` / `Windows 10 · Clipped Glass`), borderless hairline toggles (hiding missing hardware like Battery/BT!), `Use Recommended` + `Get Started`.
2. **`What's New`**: Header `What's New` + version pill (`v1.2.1`); clickable rows with left category icon + right `›` chevron (**NO** redundant `NEW` badge on every row, only `BETA` if applicable!); footer `Changelog ↗` + compact `Got It`.
3. **`Update Available / Applying`**: Version diff (`v1.1 → v1.2`), concise notes, `3 DIP` download + SHA-256/ECDSA verify bar, auto-backup before restart, `Later` + `Install & Restart`.
4. **`Restore Backup`**: Displays selected `.zip` metadata + **`Restore Scope` (`All | Appearance | Dock & TopBar | Perf/Tools`)** + `Cancel` + `Restore`.
5. **`Unsaved Changes`**: `Discard` (left, crimson) · `Cancel` · `Apply & Close`.
6. **`Clean Uninstall / Reset All`**: Clear list of removed vs preserved (`Data/Backups` opt-in keep), 2-step confirmation.
7. **`Diagnostics Export Summary`**: Local redaction notice, `.zip` path (mono), `Open Folder` + `Done`.
8. **`Taskbar Recovery Notice`**: Post-crash confirmation, `Open Diagnostics` + `Continue`.
9. **`Power` Dialog**: 6 circular-icon tiles + inline two-step `Confirm?` countdown bar.
---

## 9. Dock Context Menus (Zero Overflow, Zero Overlap, Unified `R_WINDOW = 20 DIP`)
All 5 Dock right-click menus share the pure-typography `System Menu` primitive (`FloatingPopover`, zero top inner gloss streak, `1px` hairlines, right-aligned monospace shortcuts, **`10 DIP` clearance ABOVE magnified icon top / Dock rim**):
- **`Start` (`Win+X`)**: Preserve all native Windows admin entries, grouping 7 secondary items under hover submenu **`System Tools ▸`** (`Event Viewer`, `Device Manager`, `Disk Management`, `Computer Management`, `Network Connections`, `Control Panel`, `Windows Mobility Center`) so the menu never clips vertically on `1080p @ 150% DPI`. Right-align keycaps (`Search  Alt+Space`, `Run  Win+R`, `Task Manager  Ctrl+Shift+Esc`). Prefer `Terminal` (fallback `PowerShell`) + `(Admin)`.
- **`Launchpad`** *(bugfix: MUST NOT inherit Win+X menu!)*: `Open Launchpad`, `Refresh Apps`, separator, crimson `Remove from Dock`.
- **`Spotlight`**: `Spotlight Search  Alt+Space`, `Clipboard History  cb`, separator, crimson `Remove from Dock`.
- **Apps (`Steam`, `Edge`, etc.)**: Running = *(optional open window list if 2+)*, `Show / Minimize`, `Always on Top` (synced with PowerTool `Win+Ctrl+T`), `Open New Window`, `Hide to TopBar Tray` | `Open File Location`, `Run as Administrator`, `Keep in Dock` / `Remove from Dock` | `Close Window`, crimson `Force Quit` (honors `Confirm Destructive Actions`). Pinned non-running = `Open`, `Run as Administrator`, `Open File Location`, separator, `Remove from Dock`.
- **Dock Empty Space / Separator**: `Visibility ▸` (`Always Show` · `Hide Over Maximized` · `Auto-Hide`), `✓ Hover Magnification`, `+ Add Item ▸` (`Start`, `Launchpad`, `Spotlight`, `Separator`) *(and `Remove Separator` when clicking a divider)*, `Dock Settings...` | `Desktop Widgets...`, `Show Desktop` | `Show Windows Taskbar`, `GlassShell Settings...`, crimson `Disable Dock`.
---

## 10. Legacy / Tech Debt → Canon
Do not copy the left column into new code. Refactor plan and priorities: `../AUDIT_REPORT.md` (local, not in git).

| Legacy / forbidden in new code | Canon |
|---|---|
| Hand-written glass alpha formulas | `SurfaceRole::alpha` (`core/src/design.rs`) |
| Inline `D2D1_COLOR_F { .. }` in `topbar/src/{flyouts,notch_island,bar}.rs` and elsewhere | `DesignTokens` colors (`gfx/src/theme.rs`) |
| Numeric corner radii in draw calls | `R_*` + `concentric_radius`, or `DesignTokens.radii` (see §6) |
| Numeric font sizes in text calls | `DesignTokens.typography` |
| Ad-hoc `stiffness` / `damping` literals, `MACOS_*` springs | Presets in `MOTION.md` §5 (`core/src/spring.rs`) |
| Local `*_MS` duration constants | `gfx/src/motion.rs` |
| `<= 50 MB` RAM cap | target `40-60 MB`, hard cap `<= 100 MB` |

Reference modules: tokens `gfx/src/theme.rs`, roles `core/src/design.rs`, motion `core/src/spring.rs` + `gfx/src/motion.rs`, primitives `gfx/src/components.rs`.
