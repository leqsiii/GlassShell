# GlassShell (rework): technical map

First taken from the code on 2026-12-22, checked again on 2026-12-23. It names symbols, not line numbers: search for them. Line counts are rounded.

Paths without a prefix start from `crates/<crate>/src/`.

## 1. Crates

| Crate (package) | LOC | Purpose | Main modules | Depends on `glass_*` |
|---|---|---|---|---|
| `core` (`glass_core`) | 32k | Pure Rust: config, paths, i18n, material tokens, springs, backup, update logic | `config`, `paths`, `design`, `spring`, `footprint`, `i18n*`, `widgets`, `spaces`, `updater`, `logging`, `atomic_file` | none |
| `gfx` (`glass_gfx`) | 26k | D2D/DWrite/DComp, glass, components, theme, motion | `surface`, `composition_blur`, `backdrop`, `theme`, `motion`, `components`, `popover`, `icons_vec`, `weather_icon`, `backdrop_luma`, `monitor` | core |
| `win_shell` (`glass_win_shell`) | 50k | All system calls: taskbar, AppBar, watchdog, tray, windows, media, audio, notifications, updater | `taskbar`, `appbar`, `watchdog`, `windows_tracker`, `tray_reader`, `system_ops`, `system_info`, `notification_bridge`, `gaming_experience` | core |
| `powertools` | 20k | Alt+Tab, Quick Look, banners, toasts, snap, ruler, color picker, DDC | `lib` (`PowerToolsManager`), `notif_banner`, `toast`, `glass_island` | core, gfx, win_shell |
| `dock` | 14k | Dock, window previews | `window`, `model`, `renderer`, `preview` | core, gfx, win_shell |
| `topbar` | 56k | TopBar, Control Center, flyouts, Island, power menu | `bar`, `flyouts`, `control_center`, `notch_island`, `standalone_island` | core, gfx, win_shell, **powertools** |
| `widgets` | 22k | Desktop widgets and gallery | `manager`, `renderer`, `state`, `gallery`, `settings_modal` | core, gfx, win_shell |
| `spotlight` | 2.4k | Search overlay | `overlay` | core, gfx, win_shell |
| `launchpad` | 3.5k | Launcher | `lib` | core, gfx, win_shell |
| `settings_ui` | 26k | Settings Center, first run, About, What's New | `lib`, `tabs`, `draft`, `model`, `sheets`, `search` | core, gfx, win_shell |
| `app` (`glass_shell`) | 5k | The only binary: wiring, main loop, CLI | `main.rs`; `build.rs` (icon, manifest, version info without external tools) | all 10 |

```
core
├─ gfx
└─ win_shell
     gfx + win_shell + core → dock, widgets, spotlight, launchpad, settings_ui, powertools
     powertools + gfx + win_shell + core → topbar
     all of the above → app
```

Versions: `windows 0.58`, `windows-core 0.58`, edition 2021. Release: `lto = "thin"`, `codegen-units = 1`, `strip`. `panic` is not set, so it unwinds (the panic hook depends on this).

## 2. Lifecycle and threads

### Startup (`app/src/main.rs`; helpers in `cli.rs`, `session.rs`, `config_apply.rs`, `appearance.rs`, `win_events.rs`, `devices.rs`)
1. `main`. `--watchdog <pid>` goes to `run_watchdog_loop` before everything else ().
2. `handle_cli_args` / `init_portable_paths_from_args`.
3. DPI Per-Monitor v2.
4. Mutex `Local\GlassShellSingleInstanceMutex`, taken **before** the panic hook. A second instance exits silently; with `--open-settings` it first sends `GlassShell.OpenSettings.v1` to the first one ().
5. Panic hook → `emergency_restore_shell()`; `OleInitialize`.
6. Hidden window `GlassShellSessionListener` (`SessionWindowGuard::create`, wndproc); `register_gaming_fse_watcher` posts `WM_APP_XBOX_MODE_CHANGED` to it. If `gaming_fse_active` is true here, the shell waits on this window before any other setup: no surface, timer, hook or worker yet. Config load and startup prompts (legacy migration, first run, What's New) run after that wait; the shell then re-checks `gaming_fse_active` and waits again if needed before creating any surface, timer, hook or worker.
7. Wait for `Shell_TrayWnd`, warm up the app index, watchdog.
8. `DockController::create`, `TopBarController::create`, `WidgetsController::create`; callbacks turn UI actions into `ShellCommand`.
9. Spotlight hotkey, volume keys (while notifications are on) and 8 `SetWinEventHook`; delayed memory trim (3.5 s) and update check (~3 s).

### Main loop
- One UI thread (STA). Queue: `CMD_QUEUE` + `push_cmd`, wake-up `wake_main_loop` (`WM_NULL`); the enum `ShellCommand` holds all cross-module actions (`ApplyConfig`, `RestartApp`, `Quit`, …). What waits in it and who is told: [INTERFACE_LOGIC.md](INTERFACE_LOGIC.md).
- While animating: frame step (topbar/island `step_frame`, `step_widgets_frame_global`, `step_overlays_frame`,) → `pump_messages_coalescing_mouse` → `wait_for_vblank_or_fallback` (`gfx/surface.rs`, `DwmFlush`).
- No animation: `GetMessageW` (), 0% idle CPU. While Xbox mode is active the loop serves only `ShellCommand::XboxModeChanged`, lock/display state, display changes, quit and restart; other commands are consumed and dropped.
- Modal windows run their own loop `gfx/popover.rs run_modal_frame_loop`; the background (Dock and others) ticks through `register_bg_shell_tick`.
- Frame tracing: `GLASSSHELL_PERF_TRACE=1` (`gfx/perf_trace.rs`).

### Background threads (all named `glass-*` unless noted)
| Where | Threads |
|---|---|
| Long-lived `win_shell` listeners | `tray-host`, `smtc-monitor`, `media-mta`, `winrt-mta`, `audio-events`, `mic-monitor`, `cam-monitor`, `file-transfers`, `notif-bridge`, `clipboard-listener`, `audio-viz`, `spatial-audio`, `haptics` |
| Icons / index | `dock-icons`, `lp-icons`, `spot-icons`, `alttab-icons`, `island-icons`, `exe-meta`, `apps-scan`, `apps-prewarm`, `recent` (Jump List of one Dock menu) |
| Operation workers | `cc-ops-worker`, `brightness-worker`, `wp-bg/thumbs/hero/apply/import`, `quicklook-load/ocr`, `bt-probe`, `wifi-probe`, `spaces-restore/snap` |
| Unnamed `std::thread::spawn` | weather (`topbar/weather_flyout.rs`, `widgets/manager.rs`), settings actions |
| `glass-input-hooks` | all low-level keyboard hooks (`powertools/src/input_hooks.rs`), while at least one is needed |
| `glass-ear-pause` | pauses and resumes the players (`win_shell/src/ear_pause.rs`); started by the first change of a bud, only with the option on |
| `glass-desktops` | asks Windows which cloaked windows are on another virtual desktop (`win_shell/src/windows_tracker/other_desktops.rs`); started by the first one, for the Dock (only if Windows shows all desktops on the taskbar), the pinned window widget and players without a title; sleeps between window changes. `glass-desktops-now` asks once for Alt+Tab, Spotlight, a click on a notification or a track |
| `glass-mouse-hook` | `WH_MOUSE_LL` outside-click hook for transient modals (`gfx/popover.rs`), while at least one modal is open |
| `glass-menu-keys` | `WH_KEYBOARD_LL` of a menu that leaves the active app active (`gfx/popover.rs`), while it is open |
| `glass-grab-move` | `WH_MOUSE_LL` of Alt+drag (`powertools/src/grab_move.rs`), only with the option on |
| `glass-cursor-blur` | motion blur of the pointer (`powertools/src/cursor_blur.rs`), only with the option on; sleeps while the mouse rests, one frame per refresh while it moves; a 50 ms timer only while a program of the administrator is in front |
| `glass-flyout-ops`, `glass-open-recent` | short flyout clicks, one after another; opening a recent file |

Results return to the UI thread through `PostMessageW(WM_APP_*)`.

### IPC and messages
- `WM_APP_*` constants are declared at the top of the receiving module: `dock/window.rs`, `topbar/bar.rs`, `topbar/flyouts.rs`, `settings_ui/lib.rs` (handled in `window_proc.rs` of each), `powertools/*`, `app/main.rs` (+245, +246, +249, +260 to +267; +267 is `WM_APP_XBOX_MODE_CHANGED` on the session window). Crate ranges overlap, which is fine only for different HWNDs; check new messages to the session window for collisions.
- `session_wnd_proc` receives: end session, lock/unlock, theme/display/DWM color changes, power, devices, `WM_HOTKEY`, powertool hotkeys, Xbox mode changes (`WM_APP_XBOX_MODE_CHANGED`), timers 9002-9010.

### Timers
`SetTimer`: `dock/window.rs` (the most), `dock/preview.rs`, `topbar/bar.rs`, `widgets/manager.rs`, `powertools/{layout_indicator,toast,notif_banner}`, `win_shell/tray_reader.rs`. At idle the frame trace shows no frames; the Top Bar clock timer is the only regular one.

### Shutdown / restart
- Exit (): tray → gamma → taskbar → work area → `shutdown_ui_caches_and_gfx` (all caches → `shutdown_shared_gfx`) → `shutdown_audio_thread_locals` → OLE → release the mutex.
- Restart: `ShellCommand::RestartApp` → new process with `--wait-pid <pid>` ().
- Update: `launch_staged_updater` after the mutex is released (); it runs `--apply-update`, then `--post-update`.
- Crashes: panic hook (`win_shell/taskbar.rs`) and the external watchdog (`win_shell/watchdog.rs`).

## 3. Graphics, windows, compositing

### Surface
- `GfxSurface` `gfx/surface.rs`: shared D3D11 (hardware → WARP) + D2D + DWrite + DComp (`acquire_shared_gfx`), one flip swapchain per window (`create_surface_pipeline`). Windows use `WS_EX_NOREDIRECTIONBITMAP`.
- Swapchain binding: Win11 → `WinRtSwapChainVisual` in the shared `Windows.UI.Composition` host (); otherwise `IDCompositionTarget` (). A second target on the same HWND with a host backdrop gives a black background (Win11 24H2+).
- Device lost: `recover_after_error`. Brush and geometry caches live inside the surface.

### Glass: three paths
| Tier (`gfx/backdrop.rs`) | Build | How |
|---|---|---|
| `Win11RoundedBlur` | ≥22631 | `RoundedBlurBackdrop` (`gfx/composition_blur.rs`): `HostBackdropBrush` → own Gaussian effect → `RoundedRectangleGeometry` clip; visual `InsertAtBottom` |
| `Win10ClippedGlass` | 17763-22630 | companion window `GlassBackdropWindow` (`backdrop.rs`) + `apply_backdrop_ex` (Mica through `DWMWA_SYSTEMBACKDROP_TYPE` or `SetWindowCompositionAttribute` blur/acrylic) + `SetWindowRgn` |
| `BasicFallback` | <17763 / unknown | solid fill |

- A surface asks `has_native_blur()` (`backdrop.rs`) whether to take the first path, not the Windows version.
- Cards with atomic blur + content animation: `CompositionCardLayer` (`composition_blur.rs`), `GfxSurface::new_for_card_layer` (`surface.rs`), used by banners.
- The compositor, effect factories and hosts are thread-local with a refcount (`composition_blur.rs`); release them with `shutdown_composition_blur` before `OleUninitialize`.
- Move "content + backdrop" pairs atomically: `defer_window_pos_pair`, `sync_pair_rounded`, `move_pair_behind`.

### Color and material
- `SurfaceRole` (`core/design.rs`): `DesktopChrome`, `DesktopWidget`, `FloatingPopover`, `WindowSidebar`, `ReadingPane`, `ModalSheet` → `alpha()`, `blur_dip()` (28/34/36/36/40/44), `base_rgba()`.
- `DesignTokens` (`gfx/theme.rs`) + Typography/Spacing/Metrics/Radii; `draw_liquid_glass_card`, `draw_specular_rim`. Canon radii `R_*` are in `core/design.rs`.
- **Chameleon** (adaptive TopBar color): capture in `win_shell/system_info.rs` `sample_window_top_color` (active window, median of 7 points in a row 8 px below the bar, 110 ms cache, kept while our own popups are open); palette `topbar/bar.rs` `resolve_chameleon_topbar_palette`, transition `motion.approach` in `step_animation_frame`, 150/600 ms timers on events.

### Animations
- `core/spring.rs`: `SpringConfig` (presets `MACOS_*`, `IOS_ISLAND_MORPH`, `SPRING_*[_CLOSE]`, `CARD_*`), `Spring::{set_target,snap,impulse,is_settled}`.
- `gfx/motion.rs`: `*_MS` and scale constants, `global_motion`, `MotionTokens`, `FrameClock`, `CardMotion`, `HoldToConfirm`, `SwipeVelocityTracker`. Reduced Motion arrives through `set_global_motion`.

## 4. UI surfaces

| Surface | File | Entry point |
|---|---|---|
| TopBar (+ notch blur) | `topbar/bar.rs` + `bar/{render,frame,edit_mode,menus,clicks,create,controller,window_proc}.rs` | `TopBarController`; logo menu |
| Glass Island in TopBar | `topbar/notch_island.rs` + `notch_island/*.rs` (views, `events`, `input`, `inline`, `header`, `parts`, `palette`), `island_drop.rs` | `NotchIsland` (drawn inside the bar) |
| Standalone Island | `topbar/standalone_island.rs` + `standalone_island/*.rs` (views, `events`, `input`, `placement`, `wndproc`) | `StandaloneIslandController`; created in `app/main.rs` |
| Shared by both Islands: header (pages, focus and microphone switches, tooltips), tabs (devices, shelf), seek row, player buttons, quick actions; notices inside the open Island; lists (notifications, app volume) | `topbar/{notch_island/header,island_tabs,island_common}.rs`; `topbar/island_notice.rs`; `topbar/{island_notifications,island_mixer}.rs` | `draw_island_header`, `draw_*_tab`, `IslandPaint`; `NoticeStrip`; `Inbox`, `Mixer` |
| Focus round of the Island; song lyrics of the Island, the player and the music widget | `powertools/src/focus_timer.rs`; `win_shell/src/lyrics.rs`, `core/src/lyrics.rs`, `gfx/src/lyrics_view.rs`; lines, wheel and clicks of the Islands and the player: `topbar/src/lyrics_card.rs`; the widget: `widgets/src/media_card.rs` | `toggle_focus_timer`; `lyrics_for`, `draw_lyrics`; `draw_lyrics_stage`, `draw_lyrics_card`; `draw_lyrics_page` |
| Charge of devices: time left, names, gamepads | `core/src/{battery_history,device_names}.rs`, `win_shell/src/{bluetooth,airpods,dongle_mouse,gamepad}.rs` | `record_battery`, `battery_time_left`, `set_device_name`, `refresh_gamepads` |
| Control Center | `topbar/control_center.rs`, `control_center/*.rs` (one file per part; `input.rs`, `layout.rs`, `ops.rs`, `window.rs`) | `show_control_center*` |
| Flyouts (sound, wifi, bt, mic, media, tray, layout, projection…) | `topbar/flyouts.rs` + one file per panel in `flyouts/`, `layout`, `open`, `refresh`, `window_proc` | `FlyoutKind`, `show_*_flyout` |
| Weather / power menu / tooltip / media banner | `topbar/{weather_flyout,power_menu,tray_tooltip,media_banner}.rs` | / / / |
| TopBar popup manager | `topbar/popover_manager.rs` | `PopoverManager` |
| Popover / context menus | `gfx/popover.rs` | `show_glass_popover*`; confirm: `gfx/confirm_dialog.rs`; color editor: `gfx/color_editor.rs` |
| Dock / previews | `dock/{window,preview}.rs` + `window/*.rs` (`placement`, `backdrop`, `preview`, `refresh`, `input`, `menu`) | `DockController` |
| Theme switch, wallpaper change | `gfx/theme_fade.rs`, `gfx/wallpaper_follow.rs` | `apply_shell_config_diff`, `DesktopPictureChanged` in `app/main.rs` |
| Notification banners | `powertools/notif_banner.rs` + `notif_banner/{cards,layout,queue,host}.rs` | `show_notification_banner*`, `show_status_banner` |
| Toasts / HUD | `powertools/toast.rs` | `show_hud_toast*`, `StatusEventKind` (routing) |
| Widgets (11: Clock, Calendar, Weather, Battery, Notes, Photos, Notifications, Media, Stack, Calculator, PinnedWindow) | `widgets/{manager,renderer,state}.rs`, `manager/{media,weather,lifecycle,modal,wndproc}.rs` | `WidgetsController` `manager.rs`; gallery `gallery.rs`; settings `settings_modal.rs` |
| Launchpad | `launchpad/lib.rs` | `show_launchpad*` |
| Spotlight | `spotlight/overlay.rs` | `show_spotlight*` |
| Start Menu | `spotlight/start.rs` + `start/{view,tabs,input,paint,menus,wndproc}.rs` | `show_start` |
| PowerTools (alt_tab, quick_look, color_picker, screen_ruler, spaces_snap/editor, grab_move, win_key_hook, layout_indicator, window_tools; all low-level keyboard hooks use the `glass-input-hooks` thread, `input_hooks.rs`) | `powertools/` | `PowerToolsManager` `lib.rs` |
| Settings Center | `settings_ui/{lib,render,actions,apply,wallpaper,tabs,draft,sheets}.rs`, `settings_ui/tabs/` | `show_settings_window*` `lib.rs` |
| First run / About / What's New | `settings_ui/{first_run,about,whats_new_modal}.rs` | |

**Settings tabs** (`SettingsTab`, `settings_ui/model.rs`), 18 in the order of the sidebar: General, Appearance, Wallpaper, Animations, Music; Dock, Previews, TopBar, Island, Spaces, PowerTools; Displays, NotificationsPrivacy ("Notifications"), Battery, Performance; BackupRestore, FootprintCleanup ("Privacy & Data"), UpdatesAbout. Pages: `tabs/shell_pages.rs` (Displays, Dock, TopBar, Island), `tabs/system_pages.rs` (General, Performance, Battery, PowerTools, Notifications, Privacy), the rest in `tabs.rs`. Small pictures: `tabs/minis.rs`. `NEW_SETTINGS` in `tabs.rs` lists the rows with the "New" badge. Changes go through Draft → Review → Apply/Discard (`draft.rs`).

## 5. Configs, data, logs, build

### Where data lives (`core/paths.rs`)
| Condition | Folder |
|---|---|
| `--data-dir <dir>` | `<dir>` |
| `--portable`, a `portable.mode` file, or the exe folder is writable and there is no old `%APPDATA%\GlassShell\config.toml` | `<exe>\Data` |
| An old AppData config exists (no marker) or the exe folder is read-only | AppData (fallback) |

- `debug` and `release` differ only in the exe location (and `--modal-demo`, which only debug has): `target\debug\Data\`, `target\release\Data\`. On a machine with an old AppData config, both builds use it, so use `--data-dir` to isolate them.
- Inside `Data`: `Config\{config.toml, config.bak.toml, topbar_modules.json, manifest.toml, update_history.toml, battery_history.toml, device_names.toml, clock_state.txt}`, `Logs\`, `Cache\`, `Themes\`, `Profiles\`, `Backups\`, `Wallpapers\`, `clipboard.dat`, `clips\`. An old flat `Data\config.toml` is migrated (`paths.rs`).
- Path tokens in exports: `%GLASSSHELL_DIR%` and others (`paths.rs`).
- **Log:** `<Data>\Logs\glass_shell.log` (rotates at 1 MiB → `.log.1`), default level `Warn`, secrets removed by `redact_sensitive_text` (`paths.rs`). API: `log_msg(level, module, msg)` (`core/logging.rs`).
- Config schema: `core/config.rs` (`AppConfig`; sections Theme, Dock, TopBar, GlassIsland, Widgets, PowerTools, Performance, Animation, Wallpaper…).

### CLI
`--version|-V`, `--check-portable`, `--portable`, `--data-dir <d>`, `--open-settings`, `--open-settings-tab <t>`, `--no-legacy-prompt`, `--autostart`, `--export <f>`, `--import <f>`, `--diagnostics <f>`, `--uninstall`, `--uninstall-self`; internal: `--watchdog`, `--wait-pid`, `--apply-update` (`--no-restart`), `--post-update`; debug build only: `--modal-demo <dialog>` (pass `--data-dir` too, see `app/modal_demo.rs`).

### Scripts and CI
| File | What it does |
|---|---|
| `scripts/build-portable.ps1 [-TargetExe p] [-TargetExeArm64 p] [-SkipBuild]` | release build → `dist\GlassShell-v*-Windows-x64-Portable\`, with `-TargetExeArm64` a second one for ARM64 (+`portable.mode`, `Data\`, `Wallpapers\`, docs) → ZIP, `release-manifest.toml`, `SHA256SUMS.txt`. Deletes the earlier folder and ZIP of the same version |
| `scripts/profile-runtime.ps1 [-DurationSeconds 1800] [-SampleIntervalSeconds 10] [-OutCsv f]` | measures running `glass_shell` processes: PrivWS/WS/Commit/GPU/handles/threads by role |
| `scripts/sign-manifest.ps1 -GenerateKeyPair \| -Sign \| -Verify` | ECDSA P-256 manifest signing (CNG). The private key stays outside the repo |
| `.github/workflows/ci.yml` | push/PR to `main`: fmt, check, clippy `-D warnings`, test, secret scan, portable build and smoke test (`--version`, `--check-portable`, `Data\Config\config.toml` appears) |
| `.github/workflows/release.yml` | tag `v*.*.*` or manual run: compare the version with `Cargo.toml`, test, msvc build, optional Authenticode, manifest signature, GitHub Release |

Other docs: `docs/{ARCHITECTURE,UPDATE_SYSTEM,PORTABLE_GUIDE,BACKUP_AND_CLEANUP,RELEASE_GUIDE,RELEASE_VALIDATION_CHECKLIST}.md`.

## 6. Pitfalls and tech debt

What was checked and what is open: `docs/audit/AUDIT.md`. Older design debt: `docs/AUDIT_REPORT.md`. Both are local files, not in git.

### Errors and the log
- `log_msg(level, module, text)` works in every crate. Blur failures are logged inside `RoundedBlurBackdrop::new`, so an `.ok()` after it is fine.
- About 3300 places still use `.ok()` / `let _ =`. Most are harmless clean-up calls; do not add new ones where the user would see the effect.
- No glass on screen: search the log for `[blur]`, then check the build (tier), the blur setting, and that the window has no second DComp target.

### Hardcoded values
The current number per crate is in `crates/core/tests/design_literals.rs`. It may only go down.

`WindowLayer` and `classify_device` are not used outside `core`.

### Monoliths
`topbar/notch_island.rs` 7k, `standalone_island.rs` 6k, `app/main.rs` 4k, `settings_ui/lib.rs` 5k, `bar.rs` 4k. Read them only by ranges.

### Deferred until after 1.1.3
From an audit; only the last item was checked again against the code.
- With `topbar.enabled = false` the Top Bar still creates its swapchain and starts `globalmenu`, `tray-host`, `smtc` and `mic`; the update check loop runs with `auto_check` off.
- `translate()` scans about 1500 unsorted keys on every call: sort them and use a binary search. About 150 keys are unused.
- `notch_island.rs` and `standalone_island.rs` share about a quarter of their lines and already differ by accident.
- Two OLE `IDropTarget` implementations, three WIC decoders, two copies of the WCAG math.
- Unused: some `ControlAction` variants, `tray_icon_px`, `release_hidden_surfaces`, `telemetry_enabled`, legacy `TopBarConfig.show_*` flags.
- `without_tests` (`crates/core/tests/support`) does not cut `pub(crate) mod tests`.

### Git
- `glassshell-rework/` is the old working copy with its own repository. Do not change it.

## 7. Verification
```powershell
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```
