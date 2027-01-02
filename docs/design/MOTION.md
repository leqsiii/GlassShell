# GlassShell OS v2.2: Window Taxonomy, VSync Springs & GPU Fluidity (`MOTION.md`, Final)

---

## 1. 6-Tier Window Layer Taxonomy
- **L1 · Desktop**: All 11 Desktop Widgets (below normal Windows apps; edit grid only in `Desktop Edit Mode`).
- **L2 · ShellChrome**: Borderless Chameleon `Top Bar`, `Dock`, `Glass Island` (`Dormant / Idle / Compact`).
- **L3 · TransientPopovers (Max 1 Open)**: `Control Center` (+ Variant 1 subpages), `Wi-Fi/Ethernet`, `Bluetooth`, `Battery`, `Sound`, `Weather`, `Calendar + Notifications`, `Media Popover`, `Glass Island Expanded`, `System Menu`, `Dock Live Previews`, `Color Editor`.
- **L4 · CommandOverlays**: `Spotlight` (`Alt+Space`, `cb`), `Alt+Tab Live Grid`, `Quick Look` (`Space`), `Launchpad`, `Spaces Grid Live Editor`, `Screen Ruler`, `Color Picker`, `Power`. Spawns on cursor's active monitor; preempts L3 & Island `P3`.
- **L5 · UtilityWindows & Sheets**: Traffic-light windows (`Settings`, `About This PC`, `Widget Gallery`, `Widget Inspector`) + all 10 parent-scrimmed modal sheets.
- **L6 · ClickThroughHUDs**: Floating Toasts, OSD, `RU/EN` flash, Privacy dots (`WS_EX_TRANSPARENT | WS_EX_NOACTIVATE`). Routes into `Glass Island` when enabled.

---

## 2. Unified Subpage Morph (Variant 1) & 2-Step `Esc` Stack
- `Wi-Fi/Ethernet`, `Bluetooth`, `Battery`, `Sound`, `Display (DDC/CI)`, `Night Light`, `Project`, `Accessibility`, `Studio Effects`, `Edit Controls` = **ONE component each** (`Title [Control] [⚙]` from Top Bar; full-shell morph `‹ Title [Control/Reset/⚙]` from Control Center `>`).
- **2-Step `Esc`**: First `Esc` navigates `‹ Back` to Control Center root; second `Esc` closes the popover.

---

## 3. MyDockFinder / Seelen UI Snappy Dock Auto-Hide (`SPRING_DOCK_HIDE`)
- **Edge Reveal**: Bottom `1-2 px` sensor → `Edge Reveal Delay` (`40 ms`) → fast GPU `TranslateY` slide-up **`0.19-0.21s, ζ 0.90`**.
- **Auto-Hide Dismiss**: Cursor exits → `Auto-Hide Delay` (`260 ms`) → fast slide-down **`0.18s, ζ 0.96`**.
- **Speed Scalar**: `effective_response = base_response / (dock.slide_speed * animations.speed)`.
- **Hide-Lock Guards**: Never hides during `Live DWM Preview` / icon→preview bridge (`260 ms`), Dock right-click menu, OLE Drag-Over, or `Always Show on Desktop` on empty desktop.
- **100% Interruptible**: Preserves `(y, velocity)` on every reversal mid-flight.

---

## 4. Glass Island Emergence & Priority Queue (`Notch` + `Standalone`)
- Standalone starts transparent at the selected monitor's DPI. The pill and its contents fade together. The backdrop follows presented geometry.
- **Dormant**: `Notch` flush inside `TopBar.height` (`0px` protrusion); `Standalone` (`smart_autohide`) retracts to top edge (`dy -16, scaleX 0.70, scaleY 0.45, opacity 0`), waking on events, OLE drag, or `4px` top-center hover (`120 ms` dwell).
- **Priority Queue**: `P0 Drag Magnet` → `P1 Transient Flash` (`Layout RU/EN`, `BT 85%`, `Power`, `Mic Mute`, `1.2-2.4s`) → `P2 Concurrent Active` (`Media + Transfer 68%` or `Timer`) → `P3 Expanded 3-Tab Hub` (`Home | Shelf | Devices`).

---

## 5. `60-720 Hz` VSync Closed-Form Analytical Spring Engine

Exact closed-form damped harmonic oscillator: identical physical feel at **`60 Hz`, `120 Hz`, `144 Hz`, `165 Hz`, `240 Hz`, `360 Hz`, and `720 Hz`** (zero `dt` blow-up!).

| Preset | Open (`response / ζ`) | Close (`response / ζ`) | Usage |
|---|---|---|---|
| `SPRING_SNAPPY` | `0.20s / 0.90` | `0.16s / 0.95` | Widget settling into its slot, buttons, cursor-prism decay (`220ms`), toggles, segments, Alt+Tab/list, Dock wave, Smart Stack flip, Chameleon tint |
| `SPRING_DOCK_HIDE` | `0.20s / 0.90` | `0.18s / 0.96` | Dock reveal/hide (`MyDockFinder / Seelen UI`, scaled by `slide_speed`) |
| `SPRING_POPOVER` | `0.27s / 0.85` | `0.17s / 0.98` | All L3 popovers, Color Editor & Dock tooltips (`dy -6→0`; `scale 0.92→1.00` where the glass can scale along, `0.96→1.00` where the blur is a window of its own); tray tooltips are instant |
| `SPRING_MORPH` | `0.34s / 0.78` | `0.26s / 0.88` | Glass Island states/tabs, CC subpages, Quick Look resize, Widget resize (`80ms` out / `+50ms` in crossfade) |
| `SPRING_SPACE` | `0.38s / 0.92` | `0.24s / 0.96` | Launchpad (`1.06→1.00` + blur), Spaces Grid, Utility Windows & Modal Sheets + `45%` scrim |

### DirectComposition VSync & Zero-Idle Contract
- Drive active ticks **strictly** via DComp compositor clock / VSync (`DCompositionWaitForCompositorClock`, `DwmFlush` fallback: `gfx/src/surface.rs`; if DWM is unavailable, sleep one refresh interval instead of spinning). Frame `dt` is clamped to `0.0002..=0.05 s`.
- Audio visualizers alone draw at most 60 frames per second; any other motion brings back the full refresh rate (`wait_for_visualizer_frame` in `app/src/main.rs`). The Dock rim pulse follows the same limit (`dock_needs_every_frame_global`).
- With the notch closed, a visualizer frame repaints only the bars over a snapshot of the Top Bar (`render_eq_only` in `topbar/src/bar/frame.rs`).
- A media widget repaints only the glow, the beat rim and the bars over two kept pictures (`render_media_frame` in `widgets/src/renderer.rs`). Any other repaint of the widget drops them.
- GPU-only `IDCompositionVisual` `Translate/Scale/Opacity/Clip` transforms during morphs (avoid per-frame SwapChain reallocations so `360 Hz` stays locked!).
- **Stop ticker completely** when `|x - target| < 0.001 && |v| < 0.001` → strict `0% idle CPU`.
- Honor `Reduced Motion Mode` & Windows Reduced Motion: windows, dialogs and color changes keep a `105 ms` fade (`REDUCED_MOTION_FADE_MS`), everything that slides, zooms or overshoots jumps to its end, hover switches at once.
- One frame per refresh for each window. A second one in the same refresh can reach the screen half painted, so `GfxSurface::begin_frame` waits for the next refresh first. Paint through it, never around it.

---

## 6. As-Shipped Duration & Scale Tokens (`gfx/src/motion.rs`)
| Token | Value |
|---|---|
| `HOVER_IN_MS` / `HOVER_OUT_MS` | `70` / `160` |
| `HOLD_TO_CONFIRM_DEFAULT_MS` / `_RELEASE_MS` | `900` / `200` |
| `RECEDE_SCALE` / `LIFT_SCALE` | `0.988` / `1.04` |
| `CARD_ENTER_SLIDE_DIP` | `14` |
| `POPOVER_ENTER_SLIDE_DIP` | `6` |
| `POPOVER_ENTER_SCALE` / `WINDOW_ENTER_SCALE` | `0.92` / `0.96` |
| `DIALOG_IN_MS` / `DIALOG_OUT_MS` | `280` / `220`, divided by the speed setting |

`MOTION_BLUR_SHUTTER_SECS` / `_MAX_DIP` / `_MIN_DIP` are `1/120 s`, `6` and `0.5` (rule in §7).

The springs in `MotionTokens` (`open_spring`, `snappy_spring`, `toggle_spring`, `tab_spring`, `pill_spring`, `layout_spring`) are the canonical ones of §5 under the name of their job. `core/src/spring.rs` also holds springs with a character of their own (`MACOS_MAGNIFY`, `MACOS_BOUNCE`, `MACOS_FADE`, `CARD_*`, the content of the Island). They go through `paced_spring`; use §5 for new work.

---

## 7. Rules for Every Transition
- **Opening and closing**: `MotionTokens::step_presence` moves the spring, `travel` and `enter_scale` turn it into a slide or zoom. They hold the Reduced Motion rule, so a window needs no branch of its own.
- **Speed**: take springs from the presets (`popover_spring`, `snappy_spring`, `morph_spring`, `space_spring`), not from `SpringConfig::SPRING_*`. Only the presets follow the user's speed setting. A spring of a surface's own, such as the content of the Island, goes through `paced_spring`, so shape and content keep their order at every speed.
- **Frame step**: `FrameClock::clamp_dt`. A lower cap slows the motion down when frames are late.
- **On its way out**: a closing window takes no clicks, wheel or keys (`is_user_input`, `ignore_input_while_closing`). A second Enter must not repeat the action.
- **Lists in a panel** (Wi-Fi, Bluetooth) come with the panel and have no entrance of their own. New data replaces the rows in place.
- **Hover** of rows and buttons in popups: `HoverFade` (`70 ms` in, `160 ms` out). Glass buttons add a glint that follows the pointer; a pressed one is shaded and shrinks to `press_scale` (`ControlLight`).
- **Light and dark**: one cross-fade over the screen (`gfx/src/theme_fade.rs`, `THEME_FADE_MS` `600 ms`). A picture of the screen covers everything while the surfaces repaint, then dissolves. A shell window that raises itself in that time goes right under the picture (`stay_under_picture`). Monitors with a fullscreen app switch at once.
- **Wallpaper**: Windows fades it for about `950 ms` and DWM does not refresh the glass above it meanwhile. `gfx/src/wallpaper_follow.rs` makes the glass follow frame by frame; its thread lives only during the fade.
- **Dock marks**: one spring per app (`morph_spring`) walks closed → minimized → open → in front, so the dot grows, stretches into the capsule and takes the accent color in one motion. At once with Reduced Motion.
- **Motion blur of content** (`GfxSurface::push_motion_blur`, never on battery power): pages of Launchpad, pages and subpages of the Control Center. It follows the speed of the spring, so it goes away by itself as the page arrives. Only for content that crosses a good part of its surface: a slide of a few DIP, lists being scrolled and content under the finger stay sharp. Off with Reduced Motion and with the software renderer.
- **Track banner and Island cards** leave by themselves with a soft fade (`MACOS_FADE` through `paced`): nobody asked them to go. A card keeps its content until it is gone, and its shape follows `layout_spring`. A click closes the banner with `popover_preset(false)`.
- **Top Bar and Dock** leave for a fullscreen app and come back with the same spring (`dock_hide_preset`).
- **Pointer motion blur** (`powertools/src/cursor_blur.rs`, off by default): faded copies of the pointer behind the real one, which is never hidden or moved. Slow movement stays sharp. Off with Reduced Motion, on battery power, and over a fullscreen game unless the user turns it on there (`cursor_blur_fullscreen`).
- **At once, without animation**: tray tooltips, Quick Look opening and closing, selection moved by the keyboard, hover with Reduced Motion.
