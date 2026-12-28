# GlassShell: project canon

The rules every change follows, and the order in which to work. Values live in the linked files, so this page has rules only. If a document and the code disagree, fix one of them in the same change.

| Question | Source |
|---|---|
| **How to add anything, and how it must look** | [DESIGN_CODE.md](DESIGN_CODE.md) |
| **Who tells whom: config, theme, popups, commands** | [INTERFACE_LOGIC.md](INTERFACE_LOGIC.md) |
| Where things are | [CODEBASE_MAP.md](CODEBASE_MAP.md) |
| What the product promises | `REQUIREMENTS.md` (local, not in git) |
| Glass, color, type, radii, icons, components | [design/DESIGN.md](design/DESIGN.md) |
| Springs, durations, Reduced Motion | [design/MOTION.md](design/MOTION.md) |
| Windows versions, window flags, budgets | [design/PLATFORM.md](design/PLATFORM.md) |
| What was checked and what is open | `audit/AUDIT.md` (local, not in git) |

**Test** marks a rule that `cargo test` checks (`crates/core/tests/canon.rs`, `crates/core/tests/design_literals.rs`).

## 1. Rules

1. **Layers.** `core` knows nothing about Windows UI. `gfx` and `win_shell` do not know each other. A feature crate does not use another one; only `topbar` may use `powertools`. `app` connects them with `ShellCommand`. **Test**
2. **One UI thread.** Slow work goes to a named `glass-*` thread and answers with `PostMessageW(WM_APP_*)`. Never hold a `RefCell` borrow while calling something that can pump messages: COM, `SendMessage`, `SHAppBarMessage`, `SystemParametersInfoW`, a menu or a dialog.
3. **Idle means 0% CPU.** No polling. A timer is one-shot or stops when its window hides. A disabled feature holds no hook, hotkey, timer or thread.
4. **Do not fight Windows.** When you answer a system message by changing a system setting, the answer brings the same message again. Change it only if it differs, and limit the repeats (`sync_managed_monitor_work_areas`).
5. **Give back what you take.** Every system change has a guard with `Drop`, is saved for the watchdog before it is made, and never records a state that GlassShell itself created.
6. **Tokens only.** Color, alpha, blur, radius, font size, spring and duration come from `SurfaceRole`, `theme`, `design`, `spring` and `motion`. The number of old literals may only go down. **Test**
7. **One alpha.** `color_with_alpha` multiplies by the alpha of the color, so pass only the fade. **Test**
8. **Text is readable on any backdrop.** Glass over the desktop takes its tokens from `DesignTokens::sampled` and its fill from `popover_glass` or `panel_glass`. If the window grows, call `grow_over`.
9. **Icons** come from `gfx` (`icons_vec`, `weather_icon`). No font characters as icons, no private copies.
10. **Every text goes through `lang.t`**, in all 25 languages, mirrored in RTL. **Test**
11. **Nothing fails silently** if the user would notice it: fall back, then `log_msg`. If an action of the user failed, show it too.
12. **Everything we write** to disk or to the registry is in `footprint.rs`. **Test** for the data folder; check the registry by hand. The recovery file of the watchdog is the exception: it is deleted at exit.
13. **Product decisions** (removing a feature, changing behavior or the look) belong to the author. Ask first.

## 2. Adding things

The recipes are in [DESIGN_CODE.md](DESIGN_CODE.md): a setting, a page, a widget, a Top Bar module, a tile, a popup, a dialog, a hotkey, a key, a device, a notification, a command, an icon, a text, a file, a crate. Follow the recipe, then the checklist below.

## 3. Checklist for a new module

- [ ] Two monitors with different scale, one of them at negative coordinates; the primary monitor is not assumed
- [ ] Dark and light theme, a dark, a light and a mixed backdrop, blur off, High Contrast
- [ ] German (long) and Arabic (RTL) text, text scale 125% (the maximum), empty and very long content
- [ ] Reduced Motion and animations off
- [ ] Windows 10 path: no blur from `Windows.UI.Composition`
- [ ] Idle CPU and RAM did not grow (section 4), nothing runs when the module is off
- [ ] Killing the process leaves no trace in Windows; a new start right after it works
- [ ] Changing a Windows setting that the module also changes does not start a loop
- [ ] Hidden or silent over a fullscreen game
- [ ] Failure of the device, file or network it needs: fallback, log line, message
- [ ] Settings are saved, exported and reset; the footprint lists new files
- [ ] Tests for the logic without windows

## 4. Budgets

Measured on 2026-12-23: release build, Core Ultra 9 275HX, two monitors, main process. A new module must not make a number clearly worse. Repeat it as described in `audit/PROGRESS.md`, phase 0, on a PC that does nothing else.

| | Measured | Limit |
|---|---|---|
| CPU at idle, share of one core | 0.10 to 0.17% | timer ticks only, no frames |
| CPU with music and visualizers | 13 to 17% | 17% |
| Working set at idle | 32 MB (private 11 MB) | target 40 to 60, never over 100 MB |
| Work per frame, 95th percentile | up to 3.7 ms | one refresh of the monitor, 4.2 ms at 240 Hz |
| `glass_shell.exe` | 11.4 MiB | explain growth over 0.5 MiB |

## 5. Done means

1. The four commands of [CODEBASE_MAP.md](CODEBASE_MAP.md) section 7 pass, and a fixed bug has a test where a test is possible.
2. It was run, and the report says for each part: run, tested, read only, or not possible here.
3. Live runs use a separate `--data-dir`. Afterwards the taskbar, its auto-hide state and the work areas are as before, and the log has no new errors.
4. The documents say what the code does. What stays open is in `audit/AUDIT.md`.
