# GlassShell: how the interface works together

Who tells whom. Where a thing lives is in [CODEBASE_MAP.md](CODEBASE_MAP.md), how to add one is in [DESIGN_CODE.md](DESIGN_CODE.md), how it looks and moves is in [design/DESIGN.md](design/DESIGN.md) and [design/MOTION.md](design/MOTION.md).

If you add a switch, a popup or a setting, find its row here first. If no row fits, add one in the same change.

## 1. The picture

```text
 Windows (hooks, WM_*, workers)          the user
        │                                   │
        ▼                                   ▼
 session window ──────────┐      Dock · TopBar · Island · widgets
 (app/session.rs)         │      each has a full copy of the config
        │                 │                 │ callback (DockAction, TopBarAction, …)
        │                 ▼                 ▼
        │            push_cmd  ·  config_changed
        │                 │
        │                 ▼
        │     CMD_QUEUE ── main loop (app/main.rs) ── apply_shell_config_diff
        │        waits while a window                      │
        │        runs its own loop                         ▼
        └── what cannot wait goes            Dock, TopBar, Island, widgets,
            straight to the open window      toasts, banners, PowerTools
```

- Everything on screen belongs to one UI thread. Workers only post messages.
- Feature crates do not know each other. They report an action to `app`, and `app` tells the others. The one exception: `topbar` uses `powertools`.

## 2. Surfaces

| Surface | Opened by | Kind |
|---|---|---|
| Dock, TopBar, standalone Island, desktop widgets | the start of the shell, their switch in Settings | always there, never in the modal stack |
| Notification banners, toasts, tooltips | events | on top, never take the focus, never in the modal stack |
| Flyouts, Control Center, menus, power menu, Start, Spotlight, Alt+Tab, widget gallery and widget dialogs | a click, a key, a command | temporary: `ActiveModalGuard::register_transient` |
| Launchpad, color picker, ruler | a click, a key | full screen: `ActiveModalGuard::register_overlay` |
| Settings, About, first run, What's New, sheets, confirm dialogs, color editor, Spaces editor | a command, another window | stays until it is answered: `ActiveModalGuard::register` |

Rules of the stack (`gfx/popover.rs`):

1. An outside click closes a temporary window. It does not close one that stays.
2. A click on the Dock or the bar while something is open closes it first and runs afterwards: `defer_until_modal_closed`, or `defer_until_popups_dismissed` for a whole stack of popups.
3. A window that stays may refuse: Settings asks about unsaved changes. The answer "stay" cancels whatever asked it to close, both the kept click (`forget_deferred_message`) and the waiting commands that open windows (`set_stay_handler`).
4. Behind an open window the Dock, the bar and the widgets go on moving through `register_bg_shell_tick`.
5. A window that stays, opened over another one that stays, owns the input: `ActiveModalGuard::register` makes the lower one its owner and disables it. Drop the guard before `DestroyWindow`.

## 3. The command queue

`push_cmd` adds a `ShellCommand`, the main loop takes it. **While any window with its own loop is open, the queue waits.** That one fact causes most of the bugs between surfaces, so:

| What comes while the queue waits | What happens |
|---|---|
| A config change of the Dock, the bar, the Island or a widget, Settings open | goes into the open Settings at once: `change_open_settings_config` |
| The same with another window open | waits; changes that wait together become one command |
| A theme picked in a popup | the rest of the shell is repainted at once: `show_theme_behind_popup` |
| A Windows light/dark change, Settings open | `WM_APP_WINDOWS_THEME` puts it into Settings and the shell |
| `OpenSettings`, `OpenSettingsTab`, Settings open | the open window comes to the front, on that tab |
| Window list, full screen, Settings open | the Dock and the bar are told directly: `queue_waits_for_settings` |
| The search hotkey, Settings open | the search opens over Settings: `open_spotlight_over_settings` |
| PowerTools hotkeys, Settings open | run directly: `dispatch_live_powertool_hotkey_guarded` |
| A lone Win tap, Settings open | Settings closes (`close_open_settings`), then the chosen menu opens; the answer "stay" drops the tap |
| Win+P, Settings open | nothing |
| Xbox mode starts, Settings open or a modal is up | the watcher calls `glass_gfx::dismiss_all_modals()` and `glass_settings_ui::force_close_open_settings()`, then queues `ShellCommand::XboxModeChanged`; the main loop pauses the whole shell. Settings hides at once and closes once a running apply returns its result |
| Timers and probes (`SlideshowTick`, `CheckLightSwitch`, `ScanPods`, …) | one of each waits, see `is_catch_up_command` |
| Windows notifications, Settings open | Windows shows them itself; they are not shown again afterwards |

A new command that must work with Settings open needs a row here and a direct path.

## 4. The config: one owner, several copies

`app` owns the config. The Dock, the TopBar, the Island and the widgets each hold a full copy and change that copy. A copy can be old, so **a copy is never applied whole**:

1. The part changes its copy and reports it.
2. `config_changed` compares it with what that part had before (`HELD_CONFIGS`, one per `ConfigHolder`). Only the difference counts.
3. `AppConfig::with_changes` puts the difference into the live config. A list, such as the pinned apps, counts as one value.
4. The result is saved, and `apply_shell_config_diff` tells everybody. No part writes the config itself. A change that still waits when the shell ends is saved on the way out (`take_waiting_config`).
5. `sync_config_copies` gives all copies the new config.

Two parts that change different settings at the same time both keep their change. If they change the same setting, the later one wins.

**Settings** works on a draft (`draft_mgr`). Nothing outside changes until "Apply", which saves and calls the same `apply_shell_config_diff`. A change from outside goes into the applied config and into the draft, and the unsaved edits stay.

## 5. One value, everybody who shows it

| Value | Can be changed in | Who follows |
|---|---|---|
| Dark or light | Settings, Control Center, the Display flyout, menus, search, the schedule, Windows | everything: one picture of the old theme covers the screen (`cover_screen_for_theme_change`), all repaint under it, then it dissolves; the day and night wallpaper changes too |
| Accent, glass, corners | Settings, wallpaper (automatic accent) | Dock, bar, Island, widgets, toasts, banners, PowerTools (`sync_live_powertools_state`) |
| Wallpaper | Settings, search, slideshow, Windows | glass of all surfaces, adaptive color of the bar (`desktop_picture_changed`) |
| Language, text direction | Settings | every `lang.t`; the tray icon of the Dock, banners and toasts get it from `apply_shell_config_diff` |
| Motion, Reduced Motion | Settings, Windows | one global value (`set_global_motion`); no surface keeps its own |
| Transparency, energy saver | Windows, Settings | each surface through `effective_theme_for` or its own refresh |
| Keep awake | Control Center, battery flyout, the bar, Settings, a hotkey | PowerTools, the cup in the bar, a toast |
| Do not disturb | Windows only; the tile and the calendar open its page (`open_focus_assist`) | banners, toasts (`is_focus_dnd_active`) |
| Volume, brightness | keys, Control Center, flyouts, Windows | the level card of the Island or a toast, open sliders |
| Control Center tiles | Control Center itself | the bar and the standalone Island open the same layout |
| Pinned apps | the Dock, Start and Launchpad, each has its own list | only the one where it was pinned |
| Notifications on/off | Settings | banners, toasts and the native popups of Windows, together |
| Xbox mode (Full Screen Experience) | Windows only | `register_gaming_fse_watcher` posts `WM_APP_XBOX_MODE_CHANGED` to the session window and `gaming_fse_active` is the truth. While it is active, `DockController::set_shell_suspended`, `TopBarController::set_shell_suspended`, `StandaloneIslandController::set_shell_suspended` and `WidgetsController::set_shell_suspended` hide and suspend the surfaces; `PowerToolsManager`, hooks, hotkeys, timers, banners, toasts and listeners stop, and open Settings and popups close. It resumes only when Xbox mode is off and neither `session_locked` nor `display_off` is set. |

A switch never keeps its own truth. It shows the config, or what Windows reports, and changes when that changes.

## 6. Control Center and its details

The bar and the standalone Island open the same panel with the same layout. An arrow on a tile closes the panel and opens the flyout with a way back (`open_details`). "Back" returns to the same page of the panel. Without a TopBar, the Island reports a picked theme with `SetDarkMode`.

## 7. Notifications

| What | Shown by |
|---|---|
| Something the shell did (awake, power, focus) | `emit_system_status`, `emit_power_status`: the Island if it is on, else a toast |
| An error or the result of a command | `queue_bg_toast`: also from a place that has no window. The Dock and the bar report it with `ShowError` |
| A notification of an app | the banner stack, through the bridge; the native popup is hidden only if ours will be shown (`will_show_app_banner`) |

Every failed action that the user started says so on screen. A line in the log is not enough.

## 8. Before you say it works

For every new switch, popup or setting:

- [ ] Change it with Settings open and with unsaved edits there. Nothing is lost, and nothing comes back after "Apply".
- [ ] Change it in one place and look at all the others from section 5.
- [ ] Change the theme and the language while it is open.
- [ ] Open it from the bar and from the standalone Island without a bar.
- [ ] Turn on Reduced Motion, and try a right-to-left language.
- [ ] Turn it on and off quickly while a popup is open. The last state wins.

## 9. Known limits

- The question before an uninstall is a plain Windows dialog: its text does not fit the glass one.
- Win+P does nothing while Settings is open.
- Volume and brightness cards that wait for a closed window are shown with the level of that moment, not of the key press.
