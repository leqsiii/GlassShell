# GlassShell: design code

One file for adding anything new: where it goes, in which order, and how it must look. Read this file, open only the example named in the recipe, and copy its structure. The full values and reasons are in [design/DESIGN.md](design/DESIGN.md), [design/MOTION.md](design/MOTION.md), [design/PLATFORM.md](design/PLATFORM.md) and [design/WIDGETS.md](design/WIDGETS.md). The general rules, the checklist and the budgets are in [PROJECT_CANON.md](PROJECT_CANON.md).

`cargo test` checks that every file and every code name in this document still exists (`crates/core/tests/canon.rs`). If you rename something, fix this file in the same change.

## 1. Where does it go

| I add | Recipe | Also needs |
|---|---|---|
| A switch, a choice or a slider in Settings | [A](#a-a-setting) | |
| A way to customize the look | [B](#b-customization-of-the-look) | A |
| A page in Settings | [C](#c-a-settings-page) | A |
| A widget on the desktop | [D](#d-a-widget) | |
| A module of the Top Bar | [E](#e-a-top-bar-module) | G if a click opens a panel |
| A tile in Control Center | [F](#f-a-control-center-tile) | |
| A panel, flyout or menu | [G](#g-a-popup-or-a-menu) | |
| A dialog or an editor | [H](#h-a-dialog) | |
| A tool on a key combination | [I](#i-a-tool-with-a-hotkey) | A |
| A key that GlassShell takes from Windows | [J](#j-key-interception) | A |
| A device (mouse, headphones, gamepad) | [K](#k-a-device) | L |
| A message about something that happened | [L](#l-a-notification) | |
| A command in Spotlight | [M](#m-a-spotlight-command) | |
| An icon | [N](#n-an-icon) | |
| A text | [O](#o-a-text) | |
| A file, a cache or a registry value | [P](#p-a-file-or-a-registry-value) | |
| A new part of the shell with its own windows | [Q](#q-a-crate) | A, G |
| An action that one part asks another to do | [R](#r-a-command) | |

A big feature is a sum of recipes. Example, battery of a new gamepad: K for reading it, L for the "low battery" message, A for a switch if one is needed, O for the texts.

**Four questions before the first line of code**
1. Does it exist already? Search for the topic in `crates/settings_ui/src/search.rs`. Extend what is there; the same thing never appears twice.
2. Which layer owns each part? Pure rules and config go to `core`, drawing to `gfx`, calls to Windows to `win_shell`, the feature to its own crate, and `app` connects them with `ShellCommand`. A feature crate never uses another one (only `topbar` may use `powertools`).
3. What does it cost when it is off or idle? The answer must be: no timer, no hook, no hotkey, no thread, no frames.
4. What does the user see when it cannot work? No device: hide it. An error: a fallback, a line in the log, and a message if the user asked for the action.

## 2. The look in one page

Never write a number for color, alpha, blur, radius, font size, spring or duration. Take a token.

### Material: decide by what lies under the window
| Under it | Tokens | Fill | Used by |
|---|---|---|---|
| The desktop or an app, small window | `DesignTokens::sampled` | `popover_glass` | flyouts, menus, HUD |
| The desktop or an app, large panel | `DesignTokens::sampled` | `panel_glass` | Control Center, Start |
| Nothing, the window is opaque | `DesignTokens::solid_window` | `draw_dialog_frame` for a dialog, tokens of the window for Settings | Settings and every dialog: questions, sheets, editors, About, the widget gallery |

- The amount of alpha and blur comes from the `SurfaceRole`: `DesktopChrome` (bars), `DesktopWidget`, `FloatingPopover`, `WindowSidebar`, `ReadingPane`, `ModalSheet`. The more there is to read, the more solid the role.
- One layer of glass. Never put a glass card on glass: use a tint, a divider or space.
- `sampled` picks dark or light ink from what is behind the window. If the window grows, call `grow_over`.
- Backdrop by `os_backdrop_tier`, and always a solid fill as the last step. Windows 10 has no live blur.

### Color
- One accent (`#D61F69` by default, the user can change it). One solid accent button per window. A selected choice is a soft accent tint with an accent rim, not a solid fill.
- Green, amber and red only for a state: good, warning, danger. Never as decoration.
- Text on a colored fill: `contrasting_text_on`. Alpha for a fade: `color_with_alpha`, and only the fade.
- Page and list pictures: a white glyph on a tile from `icon_tile`.

### Shape, text, space
| | Values |
|---|---|
| Radius | `R_HERO` 28 large panel, `R_POPOVER` 24 popup, `R_WIDGET` 22, `R_WINDOW` 20, `R_COMPACT` 18 small popup, `R_KEYCAP` 6, `R_CAPSULE` pill |
| Radius of an inner part | `concentric_radius`: outer radius minus the inset |
| Text | `T_DISPLAY` 20, `T_PAGE` 18, `T_TITLE` 15, `T_BODY` 13, `T_SECONDARY` 12, `T_CAPTION` 11, never smaller |
| Space | 4, 8, 12, 16, 24 (`tokens.space`) |

The user can change radius and text scale, so read them from `DesignTokens`, not from the constants. At most three levels of text on one surface. Numbers that change use tabular digits.

### Controls
Use `crates/gfx/src/components.rs`, do not draw a private copy: `draw_button` with a `ButtonVariant` (`Primary` once, `Secondary`, `Ghost`, `Danger`), `draw_slider`, `draw_inset_group`, `draw_empty_state`, `draw_focus_ring`. A glass button with its own shape uses `ControlLight` (`draw_fill`, then the border, then `draw_glint`) with a level from `HoverFade`, so it answers the pointer like the Control Center tiles. The window calls `surface.move_pointer` on every mouse move and paints when it returns `true`. Every control has rest, hover, pressed, focus and disabled. A width comes from the text, never from a number. Hit areas and drawing use the same rectangles.

### Motion
| What moves | Spring |
|---|---|
| Button, switch, small list | `snappy_spring` |
| Popup, flyout, menu | `popover_spring` |
| A shape becomes another shape | `morph_spring` |
| A full screen surface | `space_spring` |
| The Dock hides or shows | `dock_hide_spring` |

- Take them from the motion tokens: they follow the speed setting and Reduced Motion. Open and close with `step_presence`.
- Closing is faster than opening. A movement can be interrupted at any moment and goes on from where it is.
- A popup grows from the thing that opened it. A window in the center only fades and scales a little.
- Something the user does a hundred times a day moves very little or not at all.
- When the spring has settled, frames stop. Animating forever is a bug.

### Words
Short, plain, no technical terms. A name has 1 to 4 words, a description 3 to 6 words and only if the name is not enough. A button says what it does ("Delete note", not "OK").

## 3. Recipes

### A. A setting
Example to copy: `visualizer_in_player` (switch), `CacheLimitMb` (slider), `SetUiDensity` (choice).

**Which page.** One topic, one page. Look: General, Appearance, Wallpaper, Animations, Music. Shell: Dock, Previews, TopBar, Island, Spaces, PowerTools. System: Displays, Notifications, Battery, Performance. Maintenance: Backup, Footprint, Updates. A setting of a widget is not here: it lives in the settings of that widget (recipe D). If another page needs it too, add `group_link_row` there, never a second control.

**Which row**

| The value is | Row |
|---|---|
| on or off | `group_toggle_row` |
| 2 to 4 short choices, or more as a list | `group_choice_row` (up to `MAX_SEGMENTS` side by side) |
| a choice that is easier to see than to read | `group_tiles_row` with small pictures |
| a number the user feels, not counts | `group_slider_row` |
| a fact, nothing to change | `group_info_row` |
| a way to another page | `group_link_row` |
| rare or expert options | `group_disclosure_row`, folded |
| an action | `button_row`, or `group_action_row` when it fixes one line |

**Steps**
1. `crates/core/src/config.rs`: the field with `#[serde(default)]`, so an old file still loads. Limits of a number go to `validate_and_clamp`.
2. `crates/settings_ui/src/model.rs`: a variant of `ControlAction`. For a slider a variant of `SliderKind` with its `range`, `read`, `write` (this one rounds) and `format_value`.
3. `crates/settings_ui/src/actions.rs`: handle the action. Change `self.config`, then call `on_draft_mutated`. A slider needs nothing here.
4. The row, on its page: `crates/settings_ui/src/tabs.rs`, `tabs/{appearance,wallpaper,backup,updates,spaces}_page.rs`, `crates/settings_ui/src/tabs/shell_pages.rs` (Displays, Dock, TopBar, Island) or `crates/settings_ui/src/tabs/system_pages.rs` (General, Performance, Battery, PowerTools, Notifications, Footprint). Between `InsetGroup::begin` and `end`; the height given to `begin` is the sum of its rows, so change it too.
5. `crates/settings_ui/src/draft.rs`: `push_bool!`, `push_slider!` or an item, so Review shows the change.
6. `crates/settings_ui/src/search.rs`: a `SearchEntry` with the same id as the row. Search uses it to scroll to the row.
7. `reset_section_to_defaults` in `crates/settings_ui/src/model.rs`: reset it with the page that shows it, and only there.
8. Texts: recipe O. If the title says it all, add the id to `title_is_enough` in `crates/settings_ui/src/tabs.rs`; the description then only feeds the search. A row that is new in this release goes to `NEW_SETTINGS` there; the list is cleared when the next feature release brings its own.
9. Make it work: `apply_shell_config_diff` in `crates/app/src/config_apply.rs`. `ConfigChangeSet` compares whole groups (`general`, `dock`, `topbar`, `media` and so on), so a new field in an old group arrives by itself. Only a new group needs a new flag there.

```rust
section_heading(p, y, t("set.sec_hardware"));
let mut g = InsetGroup::begin(p, *y, toggle_row_h(p.tokens) * rows);
group_toggle_row(&mut g, p, y, "perf.gpu", t("perf.gpu_title"), t("perf.gpu_desc"),
    cfg.performance.hardware_acceleration, ControlAction::ToggleHardwareAccel, controls);
g.end(p, y);
```

**Rules of a page**
- The most used group first. A group has one topic and 2 to 6 rows. No heading over a single group.
- The title is at the start, the control at the end. In RTL both swap; the row builders do it.
- A row that cannot work now (no battery, one monitor, parent switch off) is hidden, not grey. The group height follows.
- Settings edits a draft. Nothing changes in the shell before Apply; the picture above the page (`draw_pinned_stage`) shows the draft at once.
- Resetting, deleting and turning off protection ask first (recipe H).

**Done when** the change is visible right after Apply, stays after a restart, can be found by search, is listed in Review, and Reset returns it.

### B. Customization of the look
First decide what the user changes:

| It changes | Where the value lives | Who reads it |
|---|---|---|
| the whole shell (accent, glass, radius, text) | `ThemeConfig` | `DesignTokens` builds it into the tokens, windows get it for free |
| movement everywhere | the animations group | `set_global_motion` |
| one part (Dock, Top Bar, Island) | the config of that part | that part only |
| one widget | `WidgetInstance` | that widget only |

1. Put the value into the tokens, not into each window. If you have to touch five windows for one option, it is in the wrong place.
2. Offer a few good choices first, a free value second. A free value has limits where text stays readable (`DARK_ADAPTIVE_CEILING`, `LIGHT_ADAPTIVE_CEILING`).
3. Show the result in the picture above the page: `draw_appearance_live_preview` or the one of its page.
4. Colors: `crates/gfx/src/color_editor.rs`. Do not make a second color picker.
5. Then recipe A. Check dark and light, a dark and a white wallpaper, blur off.

### C. A Settings page
Only when a topic has 5 or more rows and fits no page. Most features need a group, not a page.
1. `SettingsTab` in `crates/settings_ui/src/model.rs`: the variant, `ALL`, `label`, `description`, its place in `SidebarGroup`, and `reset_section_to_defaults`.
2. `render_tab_content` in `crates/settings_ui/src/tabs.rs`: its render function. For a picture on top also `stage_h` and `draw_pinned_stage`.
3. `crates/settings_ui/src/lib.rs`: the glyph in `draw_sidebar_tab_icon`, the tile color in `draw_sidebar_tab_tile`.
4. `tab_from_id` in `crates/settings_ui/src/whats_new_modal.rs`, then recipe A for each row.

### D. A widget
Example to copy: Calculator for the wiring, `crates/widgets/src/battery_card.rs` for the drawing.
1. `crates/core/src/widgets.rs`: `WidgetKind` with `ALL`, `id`, `default_size`, `max_instances`, `supported_sizes`. If it shows live data, add it to `is_dynamic_live_widget`; if not, leave it out and it never wakes the CPU. Its own options are fields with `#[serde(default)]` in `WidgetInstance`.
2. Drawing: a new `*_card.rs` file in the `widgets` crate, called from both matches in `crates/widgets/src/renderer.rs` (the widget alone and inside a Smart Stack).
3. Clicks: `WidgetHitAction` and its rectangles in `widget_action_rects_ex` (`crates/widgets/src/state.rs`). Draw from the same rectangles. Handle the action in `crates/widgets/src/manager.rs`.
4. Gallery: `widget_kind_label` and `kind_desc` in `crates/widgets/src/gallery.rs`.
5. Settings of the widget: `crates/widgets/src/settings_modal.rs`, and `STACKABLE_KINDS` if it may be in a stack.
6. Data comes from a worker or a cache. Never read a file, the network or a device while drawing.

**Look**
- One material: the glass of the widget. No cards inside. Padding 16, 14 or 12 by size.
- One main thing (a number, a time, a picture), one line of context, one line of detail. Small shows only the main thing; a larger size shows more, not the same thing larger.
- Controls are quiet and appear on hover. The accent marks one thing.
- Empty state: a glyph, one line, one action.
- At most one repaint a second, and only while the widget is visible.

### E. A Top Bar module
Example to copy: `AudioEqualizer`.
1. `crates/core/src/topbar_modules.rs`: `TopBarModuleId` with `ALL`, `as_str`, `from_str`, `is_left_zone`, `default_mode`, `i18n_key`. The default is `Contextual` (shown when it has something to say) or `Hidden`. `Show` only for something everybody needs all the time.
2. `crates/topbar/src/bar.rs` and `crates/topbar/src/bar/`: search for `TopBarModuleId::AudioEqualizer` and add the new one in each place: glyph, width, drawing in its zone, hit zone. The width used for layout and the drawn width must be equal.
3. A click: a variant of `HitZoneKind`, which opens a panel (recipe G).
4. Settings: `draw_module_glyph` in `crates/settings_ui/src/tabs.rs`. The list of modules picks it up from `ALL`.

**Look:** one glyph, or a glyph and a short value. Same line weight and optical size as its neighbours, one ink, color only for a warning. No own background except on hover. The width does not jump when the value changes.

### F. A Control Center tile
Example to copy: `energy_saver`.
1. `DEFAULT_CONTROL_CENTER_TILES` in `crates/core/src/config.rs`: the id. The user can hide and move it from that moment.
2. `crates/topbar/src/control_center.rs`: `CcHitTarget`; `control_center/layout.rs`: `tile_def_from_id` (the second value is the arrow that opens details), `tile_display_name`, the glyph and state in drawing, and the click.
3. If the PC may lack it: a flag in `CcHardwareFlags` and a line in `visible_tile_ids_for_hw`.
4. Switching happens on a worker (`crates/win_shell/src/system_ops.rs` and `system_ops/*.rs`). The tile answers at once and returns if Windows refuses.

**Look:** glyph, name, state in one or two words. The on and off states come from the shared tile drawing, do not color a tile yourself. A tile is for something switched often; a rare option belongs in Settings.

### G. A popup or a menu
**A menu** (a list of commands) is not a new window: call `show_glass_popover_themed` with `PopoverEntry` items. Most used first, dangerous last after a divider.

**A panel** starts from `crates/topbar/src/weather_flyout.rs`:
1. Window: `WS_EX_NOREDIRECTIONBITMAP`, `WS_EX_TOOLWINDOW`, `WS_EX_TOPMOST`. Flags of other layers are in PLATFORM section 3. The body of the window procedure is inside `catch_unwind`.
2. Place: the monitor of the thing that was clicked, `fit_dpi`, `clamp_popup_rect_in_work_area`. Handle `WM_DPICHANGED` and `WM_DISPLAYCHANGE`.
3. Glass: section 2. By `os_backdrop_tier`: `RoundedBlurBackdrop`, then `GlassBackdropWindow`, then a solid fill. Register with `ActiveModalGuard::register_transient`, so one popup closes another.
4. Show it with `present_popup`. It does not take the foreground, so the active app does not blink. For keys use `is_key_down`.
5. Frames: `run_modal_frame_loop` and `step_presence`. A closing window takes no input. Brushes, fonts and geometry come from the caches of the surface, never made in the frame loop.
6. A click outside and Esc close it. Tab and arrows work, focus is visible. A second click on its source closes it.
7. A cache that outlives the window is released in `shutdown_ui_caches_and_gfx` (`crates/app/src/main.rs`).
8. Add the file to `floating_glass_reads_what_lies_under_it` in `crates/core/tests/canon.rs`.

**Look:** a title or a main value on top, groups in the middle, a link to its Settings page at the bottom. One column. The panel scrolls inside when it is higher than the screen.

### H. A dialog
| It is | Use |
|---|---|
| a yes or no question | `show_macos_confirm_dialog` with `ConfirmDialogOptions` |
| more options of one Settings row | a `SheetKind` in `crates/settings_ui/src/sheets.rs`, opened with `run_sheet` |
| an editor or a window with content | the structure of `crates/settings_ui/src/whats_new_modal.rs` |

First ask if it is needed: an action that is easy to reverse does not ask. A dialog opens at most a question on top of itself, never a second editor.

**A question.** The title is the question with the name of the thing ("Delete the note Shopping?"). The message is one sentence about what will be lost. The button repeats the verb. `danger` only when data is lost: the button turns red and the focus starts on Cancel.

**An editor or its own window**
1. A guard against opening it twice, then `monitor_from_cursor`, `fit_dpi`, and the center of the work area.
2. `cloak_dialog` until the first frame is ready, `ActiveModalGuard::register`, `fade_dialog` in and out, `run_modal_frame_loop`.
3. `DesignTokens::solid_window` for the colours (no blur behind a dialog), `draw_dialog_frame` for the body, `dialog_radius` for its corners, `DIALOG_PAD` for the margins.
4. `draw_dialog_nav` on top: Cancel, the title, Done. No second row of buttons at the bottom. Done is off until something is changed and valid.
5. Esc cancels. Enter confirms, except in a text field with several lines. Focus starts in the first field.
6. Add it to `NAMES` in `crates/app/src/modal_demo.rs`, so it can be seen with `--modal-demo` in a debug build.

### I. A tool with a hotkey
Example to copy: `center_window`; with its own overlay: `crates/powertools/src/screen_ruler.rs`.
1. `PowerToolsConfig` in `crates/core/src/config.rs`: a switch, **off by default**.
2. `crates/powertools/src/lib.rs`: a free number next to `HK_CENTER_WINDOW`; `reg_hk` in the place where the config is applied, only when the switch is on; an arm in `dispatch_hotkey_with_config`; what it holds is freed in `Drop`.
3. The tool itself in its own file of the `powertools` crate.
4. Settings: a line in the right list of `render_powertools` (Windows, Screen, Clipboard). The combination in the title becomes key caps. A small picture in `draw_tool_lead` (`crates/settings_ui/src/tabs/minis.rs`). Then recipe A, steps 2, 3, 5, 6 and 8.
5. An overlay that moves joins `is_overlays_animating` and `step_overlays_frame`.
6. The result is always visible: the window moved, or a short notice (recipe L).

`reg_hk` first asks Windows for the combination. If another program holds it, the tool falls back to the keyboard hook by itself. Choose a combination that Windows and the big apps do not use.

### J. Key interception
Only when `RegisterHotKey` cannot do it: a single key, a tap, or a combination that Windows keeps for itself. Example to copy: `crates/powertools/src/win_key_hook.rs`.
1. All low level hooks live in `crates/powertools/src/input_hooks.rs`, on one thread. Never call `SetWindowsHookExW` for the keyboard anywhere else (the one exception is `crates/gfx/src/popover.rs`: keys of an open popup). Add a `Slot`, raise `SLOT_COUNT`, and switch it with `input_hooks::set`.
2. The decision is a pure function with tests, like `eval_win_key_event`: key and state in, "pass" or "take" out.
3. The hook procedure does almost nothing, because every key of the PC waits for it: only atomics and `try_lock`, inside `catch_unwind`. It ignores keys sent by programs, ends with `CallNextHookEx` unless it takes the key, and posts a `WM_APP_*` message.
4. If you take the key down, take the key up too. Never leave a modifier pressed.
5. `crates/app/src/main.rs`: the message in the list that must be unique and, if it opens something, in the list of user input; a handler in `session_wnd_proc` (`crates/app/src/session.rs`) that calls `push_cmd`; switching at start and in `apply_shell_config_diff`.
6. Off means the slot is empty. With no slot in use there is no hook and no thread work.
7. It must let the key through in a fullscreen game and on a locked screen. After sleep `reinstall_input_hooks` puts the hooks back.
8. A setting to turn it off is required (recipe A).

### K. A device
Examples to copy: `crates/win_shell/src/dongle_mouse.rs` (USB receiver), `crates/win_shell/src/airpods.rs` (Bluetooth).
1. `crates/core/src/pods.rs`: pure rules with tests. Parsing of the bytes, `DeviceGlyph` for its picture, the level that counts as low (`LOW_BATTERY_PCT`).
2. A new file in the `win_shell` crate: `refresh_*` reads the device (always on a worker), a getter returns the last known value (safe while drawing). Export both in `crates/win_shell/src/lib.rs`. Only read; never write to a device without an explicit action of the user.
3. `crates/app/src/main.rs`, like `ProbeDongleMice` and `DongleMiceReady`: one command starts the worker and a flag stops a second one; the worker marks the result as changed and calls `wake_main_loop`; the second command publishes it.
4. How often: `probe_cadence`. It already stops in a fullscreen game, on a locked screen and when the display is off. The timer (`arm_battery_timers`) runs only while the device is present.
5. Publish it as an `IslandBluetoothCard` in `publish_device_cards`. The Island, the battery widget and the notice then show it without more work. Bluetooth devices also come up in the Bluetooth flyout and Control Center.
6. Messages: connected once each time it connects, low battery once until it is charged (`low_battery_due`), through `emit_bluetooth_status`.
7. Picture: `draw_device_glyph` and `draw_battery_gauge` in `crates/gfx/src/pods_view.rs`. No private drawing of a battery.

**Look:** picture, name, level, always in this order. An unknown level is hidden, never "0%" or "--". A sleeping device keeps its last value. A device that left disappears.

### L. A notification
Never make a window for it. Choose by meaning and call the router in `crates/powertools/src/toast.rs`; it finds the place (Island, banner or bottom of the screen) and stays silent when it must:

| What happened | Call |
|---|---|
| a switch or a state changed | `emit_system_status` with `StatusNoticePayload` |
| a level (volume, brightness) | `emit_level_status` |
| a device came, left or is low | `emit_bluetooth_status` |
| power | `emit_power_status` |
| the result of an action | `show_hud_toast_themed` |

1. Choose the `StatusEventKind`. A new kind only if no existing one fits.
2. Before the call check `config.notifications.enabled`, `is_focus_dnd_active` and `is_monitor_in_fullscreen_game`, like `show_switch_notice` in `crates/app/src/main.rs`.
3. Something that lasts (music, a timer, a copy of files) is not a notice: it is an `IslandEvent` in `crates/powertools/src/glass_island.rs`.

**Look:** a glyph, a name, a state. One line, no buttons unless the user can really do something. The same event replaces the last notice, it does not make a pile. Do not report what the user sees anyway.

### M. A Spotlight command
`crates/spotlight/src/overlay.rs`: a variant of `SpotSystemCmd` with its name, words for the search and glyph. If `app` must do the work, also a variant of `SpotlightOutcome`, handled in both matches in `crates/app/src/main.rs`. Search for `OpenFootprint` to see every place. A dangerous command asks first.

### N. An icon
Draw it in `crates/gfx/src/icons_vec.rs` with `icon_stroke` and the pixel grid helpers. Never a font character, never a copy in another crate. Compare it with the others: `cargo run -p glass_gfx --example icon_sheet -- <folder>`. It must be readable at 13 DIP, in both themes and at 100% and 150% scale.

### O. A text
1. `crates/core/src/i18n_catalog_extra.rs`: a key and 25 values, always in this order: En, Uk, Ru, Ar, Bg, ZhCn, ZhTw, Cs, Nl, Fr, De, El, Hu, It, Ja, Ko, Pl, PtBr, Pt, Sk, Es, Sv, Th, Tr, Vi.
2. Use it with `lang.t`. The key is `area.name`; the description of a row is the same key with `_desc`.
3. Before a new key look for an old one with the same meaning.
4. Do not glue a sentence from parts: the order of words differs. Check German for length and Arabic for direction.

### P. A file or a registry value
1. The path comes from `current_paths` in `crates/core/src/paths.rs`, always inside the data folder.
2. An entry in `collect_system_footprint_full` (`crates/core/src/footprint.rs`), so the user sees it and can remove it. Its purpose has a text in `purpose_key`.
3. A cache has a size limit and can be deleted at any moment.
4. A change in Windows has a guard with `Drop` and is saved for the watchdog before it is made.
5. Logs go through `redact_sensitive_text`. No names of files, windows or networks in the log.

### Q. A crate
Only if the feature has its own windows and life cycle. Add it to the workspace, to `LAYERS` in `crates/core/tests/canon.rs`, to `CEILINGS` in `crates/core/tests/design_literals.rs` with 0, and to [CODEBASE_MAP.md](CODEBASE_MAP.md) section 1. It gets callbacks from `app` and never calls `app`. Its windows follow G and H, its settings follow A.

### R. A command
A variant of `ShellCommand` in `crates/app/src/main.rs`, handled in the main loop, sent with `push_cmd`. A feature crate gets a callback from `app` and calls that. A worker never touches a window: it posts a `WM_APP_*` message, and its handler calls `push_cmd`.

## 4. Check before it is done

1. The recipe: every numbered step is done or does not apply.
2. Section 3 of [PROJECT_CANON.md](PROJECT_CANON.md): monitors, themes, languages, Reduced Motion, Windows 10, fullscreen game, idle.
3. The four commands of [CODEBASE_MAP.md](CODEBASE_MAP.md) section 7 pass, and no ceiling in the tests was raised.
4. A new user facing feature is in `crates/core/src/whats_new.rs`, `README.md` and `CHANGELOG.md`.

## 5. Common mistakes

| Mistake | Instead |
|---|---|
| The same option on two pages | one control, and `group_link_row` |
| A grey row that never works on this PC | hide it |
| A number for a color, radius or duration | a token |
| A glass card on glass | tint, divider or space |
| A window for a message | recipe L |
| A second keyboard hook | a `Slot` |
| Reading a device while drawing | a worker and a cached value |
| A timer that runs while nothing is visible | start it on show, stop it on hide |
| Hiding a failed call with `let _ =` | fall back and `log_msg` |
| Only English and Russian texts | all 25 |
