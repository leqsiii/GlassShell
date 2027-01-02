# Changelog

All notable changes to GlassShell are documented in this file.

## [Unreleased]

## [1.2.3] - 2027-01-02

Version 1.2.2 was skipped as an internal test build; all of its fixes are included here.

### Added
- **Start: apps go to the Dock.** Drag an app out of Start, from the pinned apps, "All apps" or the results, onto the Dock or the desktop. The menu of an app also has "Pin to Dock".
- **Win+N** opens the notifications of GlassShell while it shows notifications itself. In fullscreen apps, and when GlassShell leaves notifications to Windows, the key stays with Windows.
- **Accent color from the wallpaper** is now a switch in Settings → Appearance, next to the accent colors. Choosing a color by hand turns it off.

### Changed
- **Player window:** the title and the artist stand next to the cover without the pill of the app above them, and the volume row sits on one line without the app name above it. A click on the cover or the title opens its window, and the whole area lights up under the pointer.
- **Player in the Glass Island:** the title and the artist stand in the middle of the cover, without the pill of the app above them. With several players, the artist's line also names the app, and a button next to the lyrics switches to the next one.
- **Player window, new track:** it slides in and its cover fades over the old one, as in the Top Bar and the Glass Island. Switching between the players does the same.
- **Launchpad does less work:** pointing at an app repaints only its tile, and turning a page only the pages. Before, every frame repainted the whole screen.
- **On battery** the motion blur of the pointer and of the Launchpad pages rests.

### Fixed
- **Dock that follows the pointer to another screen:** it no longer freezes the shell or makes windows flicker. A pinned Dock took its reserved space along, so every move resized the maximized windows of both screens and waited for Explorer. With several screens it now reserves no space. It hides only if the settings say so: "Always show" keeps it on the screen. A Dock that stays on one screen works as before.
- **Top Bar on a second screen:** its space stays reserved. Before, Windows could miss the reservation of that bar and gave its space back whenever something changed, so windows and desktop icons slid under the bar for seconds.
- **Glass Island:** its shape, content and glass appear together at the start and after a fullscreen app. Before, the glass could come first.
- **Cover in the player window:** it stays when the window is opened again during the same track. Before, a note took its place.
- **Singles:** the name of the track is no longer repeated after the artist as the name of the album.
- **Notifications** opened from the Glass Island, a widget or a notification banner open in the panel of GlassShell. Before, the panel of Windows opened.
- **Control Center opened from the Glass Island in the Top Bar:** the arrows of Wi-Fi, Bluetooth and the other tiles, and the changes made there, work. Before, they did nothing.
- **Alt+Tab after Win+D:** the apps stand in the order you last used them. Before, Win+D shuffled the order and the wrong app was chosen.
- **Dragging an app to the Dock:** apps from the Start menu can be dropped, and the gap that shows the place of the new icon appears over the icons too. Before, only files were accepted, and the gap showed only between icons.
- **Dragging files out of the Glass Island:** the Dock and the bars keep moving during the drag. Before, they stood still until the drop.
- **Reset button of a Settings section:** its tooltip shows in full. Before, the first card of the page covered the lower half of it.

## [1.2.1] - 2026-12-31

### Added
- **Usable width of the Top Bar** (Settings → Top Bar, off by default): limits and centers the Top Bar for AMD Eyefinity and NVIDIA Surround setups. Set it with the slider or click the number and type. Each screen resolution keeps its own width, for the screen the Top Bar is on. Menus and popups stay within the bar, also when a hotkey opens them ([#10](https://github.com/leqsiii/GlassShell/pull/10), thanks to [xCDZ4](https://github.com/xCDZ4)).
- **Player in the Top Bar:** a new track slides in over the old one, as in the Glass Island, and the pill changes its width smoothly.
- **Settings explain themselves:** a line under the title says what a row does where the title was not enough: the screens of the Top Bar, Dock, Start and Glass Island, the desktop menu, the delays of the Dock and its previews, and more.

### Fixed
- **Cover of the playing track:** every player shows the cover of its own track. Browsers name the new track first and bring its cover later, and a quick skip could give a track the cover of another one, so the old picture stayed. Now a cover that comes late replaces the old one, and a track without a cover no longer keeps the previous one.
- **Dock on another screen:** it comes 0.12 s after the pointer reaches the bottom edge. Before, every move of the mouse started the wait again. A file dragged to that edge brings the Dock too. It can always come back: the strip that feels the pointer rises again when the taskbar or another window covers it.
- **Compact previews:** the picture in Settings shows what the mode does, smaller cards with the window in them. Before, it promised cards with a title only.
- **Track banner:** it no longer stutters or stays on the previous track while the Top Bar moves too. All windows shared a queue of one frame, so the banner lost up to a third of its frames. Fades also end a little earlier, once the rest cannot be seen, which saves work.
- **Volume and brightness strip:** "100%" and "Muted" are no longer cut in any language, and the icon at 10%, 20% and up to 100% is no longer the crossed-out one of a muted sound. The edges of the strip stay whole when it bounces, such as at 100% with the key held.
- **Windows Security in the tray:** a click opens it. It says where its clicks go only after the taskbar refuses an update of an icon that was never added, and GlassShell refused only the first one.
- **Apps that hide into the tray:** their icon comes back every time, such as that of RivaTuner. Windows puts its own hidden taskbar on top for a few seconds after a window hides, and the icon could go there instead of the Top Bar.
- **Tray icons behave as in the Windows taskbar:** apps learn that the pointer is over their icon, so their own tooltips work. "Safely Remove Hardware" is shown in every language of Windows, and a tooltip keeps its unread count, such as "Telegram (12)".
- **Tray icons:** a pinned icon without room in the Top Bar goes under the arrow. Before, it was not shown anywhere. If the hidden icons do not fit into the bar, the arrow opens them in a popup. An icon turned on in the Windows settings (Personalization → Taskbar → Other system tray icons) moves into the Top Bar without a restart.
- **Icon sizes in the Dock:** Start, Launchpad and Search are as large as the app icons next to them. App icons with a wide empty edge are enlarged to the same size, in Start and Launchpad too.
- **Player without a track name:** shows the name of the app without its publisher.
- **Dock when the screen resolution changes:** the Dock and its glass settle to the new size cleanly instead of showing a clipped, stretched or stale frame while Windows switches display mode. If Windows moved the Dock during the switch, it returns to its place ([#10](https://github.com/leqsiii/GlassShell/pull/10)).
- **Dock and virtual desktops:** the Dock follows the Windows setting for windows on the taskbar (Settings → System → Multitasking → Desktops). With "On all desktops" the windows of other desktops are in the Dock and its previews, and a click goes to the open window instead of starting the app again. A window on the current desktop comes first ([#11](https://github.com/leqsiii/GlassShell/issues/11)).
- **Alt+Tab and Spotlight and virtual desktops:** both follow the Windows setting for Alt+Tab on the same page, so with "On all desktops" they list the windows of other desktops too.
- **A click on a notification or on the playing track** finds the window of the app on any virtual desktop. Before, a notification started the app again and the track did nothing.
- **A click on a download in the Glass Island** shows the file in its folder, and a click on a running copy brings its window to the front. Before, the click closed the Island. While Windows does not know the full size, the row shows the size so far and the speed instead of "0%".
- **Windows 10:** a notification whose app cannot be opened opens the Action Center. Before, nothing opened.
- **Pinned window widget:** the picture stays when its window is on another virtual desktop.
- **Color editor and other dialogs of Settings:** a click on Settings no longer covers the open dialog, which left both windows impossible to close. Settings takes no input until the dialog is closed. Closing Settings from the Dock or Alt+Tab closes the dialog too.
- **Win key with Settings open:** it closes Settings and opens the menu chosen in Settings, General. Before, the key did nothing, so a newly chosen menu seemed not to work. The key also closes a menu together with the one it was opened from, and leaves Start to Windows if GlassShell cannot take it.
- **A window blocked by its own dialog:** opening it from the Dock or Alt+Tab puts the keyboard into the dialog, as the Windows taskbar does.
- **Accent from Wallpaper** (Settings → Wallpaper) works when it is turned on with a wallpaper that was set in Windows. Before, nothing changed until a wallpaper was chosen in GlassShell. The accent also follows a wallpaper changed later in Windows.
- **Center new windows:** windows that were already open on other virtual desktops no longer move at the first switch to them.

## [1.2.0] - 2026-12-29

### Added
- **ARM64:** a build of its own for Windows PCs with an ARM64 processor, such as Snapdragon, as a portable ZIP and in the Microsoft Store. The updater downloads the package of the same architecture. An x64 copy on such a PC stays x64: to change it, unzip the ARM64 package over it.
- **Date format of the Top Bar clock** (Settings → TopBar): day, month and weekday as before, day and month, weekday only, or numbers.
- **Volume on the Dock:** the wheel over an app's icon changes the volume of that app only, and the level shows above the icon.
- **Pointer motion blur** (Settings → Animations, off by default): a soft trail of the pointer's own picture during fast movement, with length, strength and starting speed. The real pointer is never hidden or delayed. It also works over programs of the administrator, except those Windows keeps in a higher layer, such as Task Manager with "Always on top". Over fullscreen programs and games it has a switch of its own, off by default. With Reduced Motion there is no blur.
- **Lyrics view:** the lyrics button in the Glass Island, the opened player and the music widget shows large lines in place of the player, and the same button closes them. All lines have one size, long ones wrap, and the sung words fill softly. In the Island and the player a click on a line plays from there, and the wheel reads elsewhere in the song; the lines return to the music after four seconds.
- **A second lyrics service:** a song without synced lyrics on LRCLIB is looked up on [lrcmux](https://lrcmux.dev). It gets the same data: the title, the artist and the length.
- **Motion blur of pages:** pages of Launchpad and pages and subpages of the Control Center blur slightly along their way while they move fast, and are sharp when they arrive. Off with Reduced Motion.

### Changed
- **Dialogs look the same everywhere:** the first run, What's New, About, questions, the color editor, the timer, the notes and the widget gallery are now opaque, in the greys of Settings with one thin edge. Before, some were glass and some were not, and the wallpaper showed through the text.
- **One motion for the whole shell:** toggles, tabs, the Settings pages and sidebar, dialogs and the layout indicator use the same five springs as the popups. The Top Bar hides and returns in step with the Dock. The animation speed setting now also covers Launchpad pages, Dock magnification, the Top Bar highlight and tray, and the pulse of the Glass Island.
- **Alt+Tab:** the highlight glides from window to window and turns at once on the next press; letting go of Alt never waits for it. The glass fades in together with its content (on Windows 11), and the frame follows the picture of each window, with no empty gaps beside narrow ones.
- **Glass Island menu:** all five pages (Home, Shelf, Devices, Notifications, Sound) are in one strip of icons, and the open page shows its name. Focus and the microphone stand apart as switches and take a colour while they are on. Pressing the open page again leaves it open. Icons have tooltips, times stand next to the seek bar, the quick actions lost their cards. The open page and the quick actions are as wide as their names, so no language is cut.
- **Status messages in the Glass Island** (copied text, window actions and the like) show the icon of their kind, and the second line under the title instead of one cut line.
- **Glass Island notices:** a notification, a device, power or volume change that comes while the Island is open now shows in a small strip inside it, on any page and over the lyrics. Before, it waited until the Island closed or was not shown.
- **Lyrics:** the page with small lyrics is gone from the Glass Island, the player and the music widget, together with its dots; the lyrics view takes its place.
- **Dock marks:** the marks under open apps are calmer, without the ring and the glow: a small faint dot for a minimized app, a dot for an open one, an accent capsule for the one in front. They now flow from one into another.
- **Page dots** in the Control Center, the Start Menu and widget stacks look and move as in Launchpad: a faint dot that stretches into a capsule for the open page. The marks in the Dock and its window previews have the same shape and motion, in the accent color.
- **Track banner:** calmer, with the cover, the title, the artist and bare buttons; the bar that counted down to its closing is gone. The next track slides in over the last one, the cover and the play button fade into the new ones. It fades away softly, and stays while the player changes tracks.
- **Track change in the Glass Island:** as in the track banner, the next title and artist slide in over the last ones and the cover fades into the new one, in the small card, the player and the resting pill.
- **Glass Island cards** (a track, a device, a level, a notification) fade away softly together with their content; before, the content was gone at once. The Island keeps the track while the player changes to the next one. A new track and other cards stay for their full time while the pointer moves over the Top Bar; before, any movement closed them.
- **First setup:** the window asks about the large parts: Dock, Top Bar, Start Menu on the Win key, Alt+Tab, Glass Island, desktop widgets, Windows notifications and the start with Windows. The last two are off until you turn them on. Battery, Wi-Fi, Bluetooth and keyboard layout in the Top Bar follow the device. Widgets start with a clock, the weather and music. Opened again from Settings, the window shows what is on now.
- **Look for new users,** also what "Reset" in Settings returns to: the clock in the middle of the Top Bar, notifications at the top in the middle with sounds, the battery as an icon, the battery warning at 25%. Existing settings stay as they are.
- **Dock:** a first start pins only a few Windows programs: File Explorer, Microsoft Edge, Notepad, Calculator and Settings. A saved Dock stays as it is.
- **Start Menu:** pinned apps that do not fit move to the next page, and a new page is added when needed. Recent files and folders can be pinned with a right click. An app pinned on another page shows "Unpin".
- Translated texts are found through a hash index instead of a scan of the whole catalog on every lookup.
- **No more quality profiles:** GlassShell looks at the processor, the memory and the graphics card at every start and picks the caches, the blur and the live previews itself. On a weak computer the blur is off, and the switch in Settings → Appearance turns it on. The choice is gone from the first setup and from Settings.
- **Energy saver of Windows** turns the blur off by itself in the Dock, the Top Bar, the Glass Island and the widgets. The switch for it is gone from Settings.
- **Text size of Windows** (Settings → Accessibility) now changes the text of the whole shell too, up to 125% together with our own text size.
- With the Top Bar turned off, the tray reader no longer wakes up on a timer.
- Internal: the largest Top Bar, Glass Island, flyout, Control Center, Dock, Start Menu, widget, banner, Settings, system call and app files are split by topic; both Islands share their device and shelf tabs; unused settings actions, config fields and 165 unused texts are gone.

### Fixed
- **Start with Windows:** if Windows does not let its entry be removed, Settings say so. Before, the switch showed "off" and the entry stayed.
- **CPU at idle:** a hidden system icon of Windows could keep the tray thread busy without end, about a quarter of one CPU core. It depended on the start of the app. Now the thread sleeps.
- **Spotlight** closes without a trace: the glass fades away together with the content. Before, an empty pane of glass stayed for a moment.
- **Windows that refuse:** "Always on top", "Hide to tray" and "Force Quit" say so when Windows does not allow them, for example for an app that runs as administrator. Such a window is no longer listed as hidden while it is still on the screen.
- **Spaces:** if a layout cannot be saved, the shell says so. Before, it said "saved".
- **Recycle Bin:** the Dock asks once before emptying it, not twice.
- **About and What's New:** the Dock and the Top Bar go on moving behind them.
- **Energy saver:** menus and dialogs of the Dock, the Top Bar, the Glass Island and the widgets follow it, like the surfaces they open from.
- **Reduced Motion of Windows** also stops the music border of the Dock. The warning before "Force Quit" is translated.
- **Settings no longer come back:** a change in the Dock, the Top Bar or a widget made while Settings or a popup is open is merged with the others. Before, the whole old settings could replace what you had just applied.
- **Control Center from the standalone Glass Island** opens the details of Wi-Fi, Bluetooth, sound, battery, display and projection, uses your own tiles, and changes the theme at once.
- **"Stay" in the question about unsaved changes** also cancels the window that was about to open. It no longer appears later, when Settings closes.
- **While Settings is open,** the shell follows a light or dark change of Windows. Notifications that Windows has shown meanwhile are not shown again, and a wallpaper slideshow does not change several pictures at once afterwards.
- **Backup:** a failed export now says so, and a finished import too. The tray icon of the Dock follows the language.
- **Tooltips:** they are as wide as their text, with the text in the middle, in the Top Bar, the Glass Island, the tray, flyouts and the Dock. A long name ends with an ellipsis. A tooltip no longer shows the name of the previous button.
- **Restore:** if one file cannot be written, all of them go back to what they were. A restore of one category no longer changes the others, and does not start without a safety copy. A failed restore now says so and offers to try again, and the chosen backup is never cleaned up as an old one.
- **Restore in Settings** keeps your unsaved changes in the other sections and waits while changes are being applied.
- **Backup list:** only backups made by GlassShell are listed and can be deleted, after a question that shows the full path.
- **Saving:** settings, Start Menu, Top Bar layout, spaces and clipboard files are written to a new file first, so a failed write leaves the old one whole.
- **Diagnostics report** no longer holds launch arguments, app lists, launch history, wallpaper and backup paths, the city or its coordinates. Errors in a settings file are logged with their place, without the text of the file.
- **Updates:** the program file is checked against the signed manifest after unpacking, right before the start and right before it replaces the old one. If the settings backup before an update fails, the update stops. Leftovers of an earlier update cannot get into a new one.
- **After a crash,** the taskbar is restored from the newest usable copy of its state. If that state cannot be saved at all, the taskbar is not hidden. If Explorer does not answer, the saved state is kept for the next start.
- **Settings of a newer GlassShell** are not opened and saved by an older one, which dropped what it did not know.
- **Removing GlassShell** shows what could not be deleted and returns an error code. It also deletes the Start Menu settings from a folder chosen with `--data-dir`.
- **Update history** has the right old version, and says "Installed" only after the new version has started.
- **Settings** fit a small screen at 150% and 200%, and open without reading every backup.
- **Glass Island** opens while Settings is open, and its Devices tab says "Charging" on mains power.
- **Full screen**: the Top Bar on every screen hides and returns at once while Settings is open.
- **Track banner:** a click closes it for good, it leaves when a program goes full screen, a new track that was reported as paused first is no longer missed, and a press taken back by moving away does nothing.
- **Dock previews** show a pause button while music plays.
- **Several screens:** after a display change the Windows taskbar no longer stays visible on the second screen, and the Top Bar keeps its space there.
- **Start Menu** no longer opens with the apps of the Dock already pinned.
- **Start Menu** shows the real names of pinned apps ("Microsoft Edge", not "msedge").
- **Saving** one file no longer waits for another that a different program holds.
- **Two backups in one second** no longer replace each other.
- `--diagnostics` and `--check-portable` return an error code when they fail.
- **Releases** are built from the exact commit of the tag, with locked dependencies and pinned actions. The signing key is never printed.

## [1.1.4] - 2026-12-25

### Added
- **Start Menu pages:** up to 8 pages with their own pinned apps, switched by the dots, the arrows or the wheel.
- **Start Menu tab groups,** and drag and drop between pinned apps, groups and pages.
- **Resize the Start Menu** from any edge or corner, with an optional size lock.
- **Settings, new *Start Menu* page:** recent files, keep the Dock visible, size lock.

Thanks to [@xCDZ4](https://github.com/xCDZ4) for these ([#5](https://github.com/leqsiii/GlassShell/pull/5)).

### Changed
- The Start Menu layout is kept in `Data/Config/startmenu.json`, is part of backups and follows a moved portable folder.
- All Apps: animated transitions, and the scrollbar hides when not used.

### Fixed
- A tap on the Win key over a maximized window opens the GlassShell Start Menu, not the Windows one.

## [1.1.3] - 2026-12-25

### Added
- **Recent documents in the Dock:** the menu of an app lists up to five of its recent files, the same ones Windows keeps for the taskbar. GlassShell saves no list of its own.
- **Glass Island, volume of each app:** the speaker button in the header lists every app that plays sound, with a slider and a mute button.
- **Glass Island, player switch:** with two or more players, the name above the track switches between them. The chosen player is also the one the Top Bar shows.
- **Glass Island, focus timer:** the timer button in the header starts 25 minutes of focus and a 5 minute break. The music pauses for the break and starts again after it.
- **Song lyrics:** synced lyrics from [LRCLIB](https://lrclib.net) in the Glass Island, the Top Bar player and the "now playing" widget, for music players. One switch for all three, off by default, because the title, the artist and the length of the song are sent there (Settings, *Music*). Still a beta.
- **Lyrics word by word:** when LRCLIB has the time of every word of a song, the line fills as it is sung. Other synced songs light up line by line.
- **Lyrics page:** the words are a second page of the player, the Island and the widget, as in a Smart Stack: dots on the edge, turned by a click or the wheel. A timing offset in Settings shifts them on every surface at once.
- **Time left** for wireless devices, worked out from their charge history: in the Battery widget and the Bluetooth menu. It appears after at least 10% of discharge has been seen.
- **Xbox and other XInput gamepads** in the Battery widget and the Glass Island, with a low battery notice. Windows reports four levels, not a percentage.
- **Your own names for Bluetooth devices:** right click a paired device in the Bluetooth menu. An empty name brings back the one from Windows.
- **Pause when an earbud comes out** (AirPods and Beats), and resume when it goes back within 5 minutes. Off by default, in Settings, *Music*. The layout of the signal is not published by Apple.

### Changed
- **Settings, new *Music* page:** the visualizer, the glow to the beat, the lyrics and the pause for earphones are in one place. They were spread over *Appearance* and *Dock*.
- Settings: *Reliable Layout Switching* is next to the language, the Dock glint next to the size of the Dock, and the light of the Top Bar next to its style.
- Settings: "New" marks what came after 1.1, not Spaces. Glass Island is no longer a beta.

### Fixed
- Windows 10: a possible fix for copies of the icons showing behind the Dock while it magnifies ([#6](https://github.com/leqsiii/GlassShell/issues/6)). Not yet confirmed on an affected PC.
- The time of the track no longer falls behind when the Island or the player is opened, or after a seek in the player app.
- The update check no longer runs into the GitHub request limit: the stable channel reads the manifest of the latest release and asks the API only when there is a new version.
- The visualizer of the Media widget no longer stutters while Glass Island is open: it showed about 15 frames a second instead of 60.
- A double click in the open Glass Island no longer opens the calendar.
- The hidden Dock no longer comes out after a click on the wallpaper while windows are open: it shows itself on the desktop only when the desktop is free.
- The Dock no longer slides out as empty glass without icons.
- The glow on the edge of the Media widget follows the beat with the widget visualizer off too.
- A seek in the player app is noticed even when Windows does not report it.
- A seek, shuffle or repeat for a player that has just closed no longer reaches another player.
- When the settings cannot be written, GlassShell says so once and offers to try again. Before, a new pin could silently disappear after a restart.
- Settings: a change that could not be saved is reported and stays a draft, instead of being saved later without a word. *Reset all* stops when the backup you asked for could not be made.
- Settings: opening the widget gallery, the Top Bar editor or the layout editor asks about unsaved changes first.
- Settings: the bar at the bottom has a *Review* button, and a long message no longer hides under the buttons.
- Settings: a click in the question about unsaved changes no longer lands on a Top Bar module behind it.
- The previews of the Top Bar and the Island in Settings show the same bar, with your own modules.
- The Calendar widget turns to the new day at midnight and after a change of the clock.
- The music that the focus timer paused starts again also after the Glass Island timer is switched off.
- Spotlight: results that arrive late no longer change what `Enter` opens.
- Spotlight: files that are found a moment later always appear. Before, their rows could stay unseen, with an empty strip of blurred glass under the list.
- Selection moved with the arrows is there at once in Start and Launchpad, and so is Spotlight opened with the hotkey.
- The Dock menu opens at once also when Windows is slow to give the recent files.
- Lyrics: a line that repeats under several times is shown every time. With larger text the lines no longer overlap.
- The volume sliders of the Glass Island follow the pointer in right-to-left languages.
- Wi-Fi and Bluetooth lists stay in place when a search ends: the rows no longer fade in again.
- The text of the Glass Island keeps pace with its shape at every animation speed. The preview in *Animations* turns round smoothly on a second click.

## [1.1.2] - 2026-12-25

### Added
- **Cursor glint styles** for the Dock: Halo, Fade or Off. Thanks to [xCDZ4](https://github.com/xCDZ4) ([#3](https://github.com/leqsiii/GlassShell/pull/3)).
- **Support GlassShell** in Settings, *Updates & About*: opens the donation page in the browser.
- **Files in Spotlight:** from two letters on, files and folders are listed with the programs, from Windows Search like in the Start menu. `Ctrl+Enter` shows a file in its folder. So the search button of the Dock and the Top Bar finds files too.
- **Smarter search:** Launchpad, Spotlight and Start forgive one wrong letter and know initials (`vsc`). In Launchpad the programs you open most come first.
- **Hide programs in Launchpad:** right click a program. Right click the empty background to see the hidden ones and bring them back.

### Fixed
- Start menu: the highlight keeps up with a fast mouse on 120-240 Hz screens. The item under the pointer lights up in place and the one before it fades, and only the highlight is painted again, not the whole menu.
- Tray icons: a program whose icon GlassShell first learns about from an update is now asked to register it again, so left and right clicks reach it. Before, the icon was shown but clicks did nothing until a restart.
- Dock and Start pins no longer disappear after a while. Pinning from Launchpad did not reach the Top Bar, which later saved its old copy of the settings over the new pin.
- Launchpad and search find programs with "Uninstaller" in their name, such as Revo Uninstaller. A shortcut is now judged by what it starts, so a program like Uninstall Tool stays.

## [1.1.1] - 2026-12-24

The portable version and the Microsoft Store version come from the same code and have the same number.

### Added
- **Drag to the desktop:** hold a dragged file on the *Show Desktop* corner of the Top Bar and all windows are minimized, so the file can be dropped on the desktop. A click on the corner brings the windows back.
- **Visualizer, place by place:** the opened player, the Top Bar, Glass Island, the Media widget and the track banners each have their own switch in *Appearance*. A new install has it on in Glass Island and the widget only; after an update every place keeps the old choice.
- **Beat Glow, place by place:** the edge that pulses with the music has its own switch for the player, Glass Island and the Media widget (the Dock already had one). After an update every place keeps the old choice.
- **Edge Trigger Width** (*Dock*): how much of the bottom edge brings a hidden Dock back, from a short strip in the center to the whole edge. It is a share of the width of each screen, so it also works when the Dock follows the pointer between monitors.
- **Light Follows the Cursor** (*Top Bar*) switches off the light that moves under the mouse pointer.
- **Reliable Layout Switching** (*General*, off by default): after the layout shortcut chosen in Windows (`Alt+Shift`, `Ctrl+Shift` or the grave key) GlassShell checks that the layout changed, and switches it itself when Windows missed the keys. Programs run as administrator and the classic console window are left to Windows.
- **Settings in the Dock:** while GlassShell Settings is open, it has its own icon in the Dock. A click brings the window back or minimizes it, a right click closes it. Clicking other apps in the Dock no longer closes Settings, and the Dock keeps showing newly opened windows.
- **Microsoft Store package** (`packaging/msix`, `scripts/build-msix.ps1`, `glass_win_shell::package`): the same program in an MSIX. Data lives in the package folder, *Start with Windows* uses a startup task, and the Store installs updates. The first start explains that the Windows taskbar will be hidden, and closing that window changes nothing.
- **Windows settings in the Store package:** the package keeps registry virtualization, so it does not write Windows' own switches. Transparency, Night light and the taskbar buttons open the page in Windows Settings. Auto-hide of the taskbar and the wallpaper work as before.
- **Notifications in the Store package** come from `UserNotificationListener`, so they follow the notification access permission of Windows. The portable version works as before.
- **Privacy policy** ([PRIVACY.md](PRIVACY.md)).

### Changed
- **One effect for all glass buttons:** Glass Island, the player, the track banner, the power menu, the weather panel and the dialogs answer the pointer like the Control Center: a soft fade, a light that follows the pointer, and a shade with a small shrink on a press. The buttons of the Island no longer push each other aside.
- **What's New** shows the features of this version.
- **Wallpaper** has one button. A picture, mode, fit, dimming, blur or color is a change like any other and reaches Windows with *Apply Changes*. A double click and the picture's menu still set it at once.
- **Do not disturb** (Control Center tile and the moon in the calendar) opens the page in Windows Settings. Windows has no supported way to switch it, and the old switch did nothing.

### Fixed
- The *Night light* tile in Control Center follows Night light that was switched in Windows Settings, also while the panel is open.
- The light on the buttons of Glass Island and the player follows the cursor: on round buttons it turns around the edge, and it no longer freezes after Windows animations were switched off and on again.
- The Start menu and popups no longer lag under a fast mouse, and an open popup no longer slows the pointer down. Thanks to [xCDZ4](https://github.com/xCDZ4) for finding the cause and for the fix ([#2](https://github.com/leqsiii/GlassShell/pull/2)).
- The bottom rows of the Dock menus could not be clicked: *GlassShell Settings*, *Disable Dock* and *Remove from Dock*.
- Setting a wallpaper no longer saves other changes that were not applied yet, and *Apply Changes* now sends new dimming, blur and fit to Windows.
- Store package: the color filters tile no longer shows "on" when it can only open Windows Settings, and the Night light tile is one button.
- Windows 11 no longer asks for your location when GlassShell starts. The background check for the "Wi-Fi connected" notice now reads the network name in a way that needs no permission.

## [1.1.0] - 2026-12-23

The big update after `1.0.2`: a full visual rework, a GlassShell Start menu and much better multi-monitor support.

### Added
- **GlassShell Start menu** (`glass_spotlight::start`, `glass_win_shell::{file_search, user_profile}`):
  - Thanks to [xCDZ4](https://github.com/xCDZ4) for the idea of a custom Start menu.
  - Pinned and recent items, all apps, the account picture and user folders, power, and one search over apps, settings and files. It uses the Windows Search index and falls back to a bounded folder walk.
  - Opens from the Dock Start button. A lone `Win` tap can open it, or keep doing what Windows does.
- **Multi-monitor** (`glass_topbar`, `glass_dock`, `glass_core::config`):
  - A Top Bar on every screen with its own module layout, or one bar split over two screens.
  - Choice of screens for the Glass Island, and a Dock that follows the pointer to the screen's bottom edge.
- **Windows requirements** (`glass_win_shell::requirements`): Settings shows what Windows has to have switched on and opens the right page.
- **Copy Specs** (`glass_win_shell::spec_report`): a detailed hardware and OS report with no serial numbers, user names or MAC addresses.
- **Timers and stopwatches survive a restart** (`glass_widgets::clock_store`).
- **Notification history in the Island**, a `Win+P` projection menu and system switch pills.
- **Wireless earphone battery** (`glass_win_shell::airpods`, `glass_gfx::pods_view`):
  - Left, right and case charge of AirPods and Beats, read from their Bluetooth LE broadcast. Windows does not report it. Scanning is passive, in 10 second windows: every minute on AC, every 3 minutes on battery, every 10 minutes in Energy Saver. Wireless batteries are not read at all in fullscreen games, on a locked session or with the display off.
  - Shown in the Glass Island, banners, the Bluetooth flyout, the Control Center tile and the Battery widget, with a low battery notice.
  - The broadcast format is not published by Apple. Charge comes in steps of 10%.
- **2.4 GHz mouse battery** (`glass_win_shell::dongle_mouse`): charge of mice on CompX receivers (GamePro Asgard Odin; ATK models are untested) in the Battery widget, the Glass Island and a low battery notice.
- **New Settings pages** (`glass_settings_ui::{model, tabs}`): *Displays* and *Glass Island*. Settings now has 17 pages in 4 groups.
- **Pictures in Settings** (`glass_settings_ui::tabs`): tiles with pictures for the theme, corners, Dock, Top Bar, Island and performance, small pictures of the tools and a map of the screens.

### Changed
- **Settings redesign** (`glass_settings_ui`, `glass_core::{i18n_catalog, i18n_catalog_extra}`):
  - The preview stays pinned while the page scrolls. The Dock and Top Bar previews follow the real buttons, calendar, date, battery and weather.
  - One row height, sliders on the row, drop-down lists and no setting shown twice.
  - About 120 names and descriptions are shorter in all 25 languages.
  - Resetting a page changes only the settings of that page. Every search result leads to its row.
- **New app icon** (`crates/app/build.rs`), drawn at build time for every size.
- **New icons** (`glass_gfx::{icons_vec, weather_icon}`): one stroke, even sizes and a pixel grid. One set of weather icons instead of two, and new sidebar icons.
- **Motion** (`glass_gfx::{motion, control_anim}`, every UI crate):
  - Popups, dialogs and Dock previews open and close the same way, and a closing window takes no clicks or keys. Hover in popups fades.
  - The animation speed setting works everywhere. Reduced Motion uses a short fade.
- **A full Dock shrinks to fit its screen** (`glass_dock::model`): icons, gaps and the wave get smaller together.
- **Default accent** is now *Malina* (`#D61F69`) for new users (`glass_core::config`).
- **Dock reveal delay** starts at 120 ms when the Dock follows the pointer. Shorter values had no effect there.
- **Less load while music plays** (`glass_win_shell::audio_viz`, `glass_widgets::renderer`): repaints happen only on new sound data, and the Media widget redraws only the parts that move.
- **Several notes in one Notes widget:** a list with its own titles beside the editor, up to 8 notes, and `2/3` on the widget to flip between them.
- **One motion for every dialog:** content and blur fade and scale in and out together, and Cancel closes at once.
- **Menus and tooltips** no longer have a pointer arrow.
- **Clear All** now empties the Windows Notification Center too, and it is there even when GlassShell's own list is empty.
- **Dialogs** share one logic: questions are a title, a text and buttons; editors use Cancel and Done at the top. The custom timer is a wheel picker without preset buttons, widget settings are grouped cards, switches are animated, and every dialog scales to fit the monitor it is on.
- **Defaults:** a lone `Win` tap opens the new Start menu, and the first-run setup offers *Start with Windows* (ticked; closing the window leaves it off).
- **Updates** are checked after launch and then once a day.
- **Visual rework** (`glass_gfx`, every UI crate): solid Settings window, lighter light glass that follows the backdrop, denser popovers over busy backgrounds, AA status colours, concentric radii, instant tooltips, and redesigned About, Launchpad, Power menu, Media Flyout and Dock state indicators.
- **Liquid Glass, colors and wallpapers** (`glass_core::{config, design}`, `glass_gfx::{theme, color_editor, composition_blur, backdrop, surface}`):
  - A new neutral dark (`#1A1A1C`) and light (`#F5F6F8`) glass palette, native blur on Windows 11 with a fallback on Windows 10, edge modes (`Off` / `Subtle` / `Prism`), a color editor (RGB/HSL/HEX, eyedropper, contrast check), `Glass Tint 0-15%`, the `Visualizer Duo` palette and built-in wallpaper management.
- **Smoother animations** (`glass_gfx::{surface, perf_trace, motion}`, `glass_dock::minimize_anim`, `glass_app`):
  - One shared composition host, fewer extra mouse move events, faster Dock hiding and an optional smooth minimize/restore animation into the Dock icon. Idle use is close to `30-40 MB` of RAM and `0.02%` CPU. Audio visualizers add some CPU load and can be turned off in Settings.
- **Glass Alt+Tab is on by default** (`glass_core::config`, `glass_powertools::{alt_tab, window_tools, quick_look, spaces_snap}`, `glass_settings_ui::tabs`):
  - `powertools.alt_tab_switcher` is now enabled (`Center Window` stays off for new users), with an `Alt+Tab` key badge in *Settings → PowerTools*. `Center Window` skips dialogs, tooltips, popups, fullscreen windows and GlassShell windows. `Glass Alt+Tab` stays out of the way of exclusive fullscreen games.
  - The PowerTools set also has the live `Alt+Tab` grid with a `Desktop` tile, `Quick Look` with text recognition, encrypted clipboard history (`cb`) with a 5-minute pause, `Screen Ruler`, `Color Picker` and `Spaces Grid`.
- **Adaptive Top Bar and smarter Dock** (`glass_topbar::{bar, control_center}`, `glass_dock::{window, renderer, preview}`):
  - The bar merges into maximized apps, plus `Top Bar Style`, a drag-and-drop editor, a fixed `Launchpad` menu, `Start → System Tools`, `+ Add Item` sync, cleaner window previews and a Dock rim that reacts to the beat.
- **Audio Visualizer, separate controls and Glass Island (Beta)** (`glass_core::{config, topbar_modules, i18n_catalog_extra}`, `glass_win_shell::audio_viz`, `glass_topbar::{bar, flyouts, notch_island, standalone_island, media_banner}`, `glass_settings_ui::{tabs, model, lib, draft, search}`):
  - **Audio Equalizer** is now called **Audio Visualizer** in all 25 languages. The old module IDs in `topbar_modules.json` still work.
  - *Settings → Top Bar* has two separate switches: **Visualizer in active player** (`media.visualizer_in_player`) and **Standalone Top Bar visualizer** (`TopBarModuleId::AudioEqualizer`). Search finds both the old and the new name.
  - Better 8-band audio analysis (`62 Hz - 4.65 kHz`). When the visualizer is off or nothing plays, it uses no CPU, threads or capture memory.
  - Smooth 5-bar and 28-bar waves, a beat-reactive rim (`Subtle` / `Medium` / `Strong`), Glass Island tabs (`Home` / `Shelf` / `Devices`), live timer controls, Wi-Fi disconnect and location prompt, Bluetooth discovery, an Energy Saver switch and a `LIVE` label for streams.
- **Control Center, notifications and widgets** (`glass_topbar::{control_center, flyouts}`, `glass_powertools::notif_banner`, `glass_widgets::{gallery, settings_modal, state, renderer}`):
  - Control Center subpages with a two-step `Esc`, brightness for several displays and `Night Light`, a combined `Calendar + Notification Center`, Windows sound sync, a `Widget Gallery` with live preview, `Inspector`, `Edit Mode` and `Smart Stack`.
- **Settings cleanup, What's New and migration** (`glass_core::whats_new`, `crates/settings_ui/src/{whats_new_modal, sheets, tabs, search, draft}`):
  - Duplicate settings removed, `↺ Reset Section`, `Ctrl+F` search (English, Russian, hotkeys), live previews, safe migration from `%APPDATA%\GlassShell` and a new **What's New** screen in all 25 languages (the `BETA` label is only on Glass Island).
- **Portable package and checks** (`scripts/build-portable.ps1`, `assets/wallpapers/`):
  - 18 built-in wallpapers in `Wallpapers\`. Checked with `728` passing tests, `0` clippy warnings (`-D warnings`) and no new dependencies.

### Fixed
- **Windows taskbar** (`glass_win_shell::{watchdog, taskbar, appbar}`):
  - After a crash or a power loss, the next start restores the user's own auto-hide setting.
  - GlassShell no longer hangs when auto-hide is turned off in Windows Settings while it runs.
- **Night Light:** the watchdog restores the screen colors after a crash.
- **Maximized windows** are no longer taken for fullscreen games, so the Island, the widgets and the Dock stay.
- **Low battery warning** comes once, at the level from Settings.
- **Light and dark switch smoothly:** the wallpaper, the Dock, the Top Bar and the widgets now change in one fade. Before, each jumped at its own moment, and widgets could keep the colors of the old wallpaper.
- **Glass follows a changing wallpaper:** it used to show the old picture for a second and then jump.
- **Widgets no longer lose a repaint** when the graphics card is busy.
- **Light theme** (`glass_gfx::{theme, weather_icon, components}`):
  - Menus, Spotlight, widgets and banners no longer look grey: their own shadow showed through the glass.
  - Weather icons, notification cards, the selected search row, shortcuts and window dots are easy to see on light glass.
- **Blur behind menus and banners** reaches full strength on fast displays. At 360 Hz sharp text could show through a menu.
- **Weather flyout** no longer shows a double colon after `H` and `L`.
- **Dark Mode tile** in Control Center shows the right state.
- **Glass of popups** (`glass_gfx::theme`, `glass_core::design`): text stays readable over bright backgrounds, and a popup that grows checks the new area too.
- **Flicker:** a half painted frame no longer reaches the screen.
- **Start menu:** no broken links in Recent, and Store apps such as AcerSense have their icon.
- **Settings:** buttons, shortcuts and page names are no longer cut in any language at 100% and 125% text. Displays have the same numbers on every page, and the wallpaper preview is readable in the light theme.
- **Translations:** 25 texts that were in English or in the wrong language, and the volume percent in right-to-left languages.
- **Errors in the log:** a failed save, hook or window is now logged. `--import` and `--export` return exit code 1 on failure, and user names at the end of a path are removed from the log.
- **Settings from `%APPDATA%\GlassShell`** are now offered for import before the first-run setup, so a fresh default file no longer blocks them.
- **Never lose a Windows toast:** notifications are queued in the Island and kept in the history.
- **Windows of programs run as administrator** can now be restored, minimized, closed and focused (`glass_win_shell::window_control`).
- **Top Bar and Settings:** fixed a Settings crash on the Top Bar tab, the Chameleon color now follows the top window, island hover rim and light layers.
- **Lower load:** fewer redraws, a parked visualizer when it is quiet, a cheaper tray refresh, weather retries with a backoff.
- **`Alt+Tab` with Settings open** (`glass_powertools::alt_tab`, `glass_settings_ui`, `glass_win_shell::windows_tracker`, `glass_app`):
  - The glass switcher now opens over Settings and other GlassShell windows. Settings has its own tile, no longer covers the app you switch to, and comes back to the front when you open it again.
  - The switcher closes even when the release of `Alt` is missed, and from the desktop the first press selects the top window.
- **Less CPU load while music plays** (`glass_dock::window`, `glass_topbar::{bar, eq_redraw}`, `glass_gfx::surface`):
  - The Dock rim pulse draws 60 frames per second instead of the full monitor rate, and the Top Bar repaints only the visualizer bars.
- **Correct app and game icons in the Dock** (`glass_core::{config, backup}`, `glass_win_shell::{shortcut, apps_index, windows_tracker, icons}`, `glass_dock::{model, renderer, window}`, `glass_app`):
  - Launchers, file managers, terminals and Steam no longer absorb the games they start (for example Counter-Strike 2), and the launcher icon is no longer overwritten. The app no longer guesses by parent process or install folder.
- **Panels of the Top Bar leave the active app alone** (`glass_gfx::popover`, `glass_topbar`): Control Center, the power menu, weather, calendar and network no longer take the focus, so the app does not blink and the bar does not say "Finder" for a moment. Typing a city or a Wi-Fi password still works.
- **The theme changes everywhere at once** (`glass_gfx::theme_fade`, `glass_shell`): a theme picked in Control Center now reaches the Dock, the widgets and the wallpaper at once, not after the panel closes. The fade no longer jumps in the middle when the wallpaper changes too.
- **Spotlight works over Settings:** `Alt+Space` opens it at once, and its theme, wallpaper and page commands work there.
- **Volume keys show one card:** the Windows volume window no longer appears next to ours. With notifications off, in fullscreen games and in Do Not Disturb Windows shows its own.
- **Glass follows what lies under it everywhere** (`glass_powertools::{alt_tab, quick_look}`, `glass_spotlight`, `glass_topbar::{power_menu, tray_tooltip}`): the light theme over a dark app no longer gives dark text on dark glass.
- **Dock** (`glass_dock`): the wave no longer shakes under a moving pointer, the music pulse keeps its frame rate while Settings is open, and the glass under it is fresh after a window is minimized.
- **Autostart and the desktop menu** (`glass_win_shell::system_ops`): an entry whose program is gone starts this copy again. An entry of another copy that still exists stays, and its switch in Settings shows as off.
- **Recovery after a crash** (`glass_win_shell::watchdog`): the taskbar comes back first, and an app that hangs no longer delays it. `taskkill` without `/F` now closes GlassShell properly.
- **Icon:** the README shows the icon of the app, not the old blue one.
  - Apps are now identified the way Windows does it (AppUserModelID and Start Menu / Desktop shortcuts), with an optional saved `PinnedApp.aumid`.

### Development
- `docs/PROJECT_CANON.md` with the rules of the project, tests that guard it (`crates/core/tests/canon.rs`), and the feature audit in `docs/audit/`.

## [1.0.2] - 2026-12-19

### Added
- **Center Window PowerTool & Updated Showcase Screenshots** (`glass_core::{config, i18n_catalog_extra}`, `glass_win_shell::spaces_win`, `glass_powertools::{window_tools, lib}`, `glass_settings_ui`, `glass_app`, `docs/screenshots/`, `README.md`): added opt-in **Center Window** (`powertools.center_window`, OFF by default = 0% overhead) that automatically centers newly opened top-level application windows once (seeding already-open windows on enable, skipping tiny popups/splashes/fullscreen games, never fighting user drags, cleaning up on `EVENT_OBJECT_DESTROY`) and centers any active foreground window on demand via `Win + Ctrl + Alt + C` (preserving natural size via `GetWindowPlacement` when maximized, DWM border compensation, Per-Monitor work area, 25 languages + Search + Draft diff); replaced `docs/screenshots/` with 13 updated live captures in `README.md`.
- **Portable Zero-Identity Notification Bridge & 5 Banner Positions** (`Cargo.toml`, `glass_core::{config, footprint}`, `glass_win_shell::notification_bridge`, `glass_powertools::{notif_banner, layout_indicator}`, `glass_widgets`, `glass_settings_ui`, `glass_app`): added optional `windows` features (`ApplicationModel`, `UI_Notifications`, `UI_Notifications_Management`), zero-idle MTA `NotificationBridgeService` (event-driven UIA toast interception watching `ShellExperienceHost.exe` `Windows.UI.Core.CoreWindow` requiring zero Sparse Package / system changes, plus optional `UserNotificationListener` / Sparse Package helper tracked under `Data/identity`), 5 banner positions (`TopRight`, `TopCenter`, `BottomCenter`, `BottomRight`, `BottomLeft`) with a floating glass dropdown and live `ActivePortable` status, hover pause, click/dismiss callbacks, and GPU surface release when idle.
- **Upgraded Desktop Widgets (11 Kinds Total)** (`glass_core::{calc, widgets, config}`, `glass_spotlight::calc`, `glass_widgets`):
  - Added **Smart Stack** (`WidgetKind::Stack` with mouse-wheel & dot cycling), **Media** (`WidgetKind::Media` with `Prev / Play-Pause / Next`), **Calculator** (shared exact evaluator in `glass_core::calc`, 20-key keypad, history line, click readout to copy), and **PinnedWindow** (`pinned_thumb.rs` live rounded `DwmRegisterThumbnail` mirror on click-through companion HWND with `Topmost` toggle and Win10 rounded clipping).
  - Added **Interactive Notes Checklists**, **Calendar** month navigation (`Prev / Next / Today`), bottom-right hover resize grip, upgraded Widget Gallery, and **Magnetic Snap-to-Grid & Alignment Guides** (`grid_overlay.rs`).
- **TopBar-Integrated Glass Island (Beta) Notch & Event Bus** (`glass_topbar::{notch_island, bar}`, `glass_powertools::glass_island`, `glass_widgets`, `glass_app`, `glass_settings_ui`): refactored `glass_island` into a zero-HWND event/timer bus (`WM_APP_ISLAND_EVENT`) and integrated a seamless concave **Notch** (`notch_island.rs`) into the TopBar with Bézier concave ears, click-through `HRGN`, hover peek (`336×56 DIP`), click expand (`412×140 DIP`), clickable album art, live 4-bar equalizer, seekable progress bar, `‹ / −15 / ❚❚ / +15 / ›` controls, live widget timer snapshots, orange/green Mic/Camera privacy LEDs, incoming notifications, layout flashes, and HUD toasts (strictly **OFF by default**).
- **Standalone `AudioEqualizer` TopBar Module & Contextual Media Equalizer** (`glass_core::topbar_modules`, `glass_win_shell::audio_viz`, `glass_topbar::bar`, `glass_settings_ui`): added live 4-bar equalizer inside the TopBar `MediaPlayer` pill plus an optional standalone `TopBarModuleId::AudioEqualizer` module (Hidden by default, `0%` CPU on pause/fullscreen).
- **Zero-Idle Keyboard Layout Indicator** (`glass_powertools::layout_indicator`, `glass_app`, `glass_settings_ui`): detects layout switches on `EVENT_SYSTEM_FOREGROUND` and `Alt+Shift` / `Ctrl+Shift` / `Win+Space` via a conditional `WH_KEYBOARD_LL` hook (0 hooks when disabled) and one-shot `90 ms` debounce; click-through `WS_EX_TOPMOST | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE` overlay across apps/games respecting fullscreen suppression.
- **Interactive Spaces Grid Editor, Native Drag-Snap & Templates** (`glass_core::{spaces, footprint}`, `glass_win_shell::spaces_win`, `glass_powertools::{spaces_editor, spaces_snap}`, `glass_settings_ui`): added normalized (`0.0..=1.0`) app-window grid layouts saved atomically to `Data/spaces.toml`, on-desktop interactive zone editor, native `Shift`+drag snapping, `capture_current_space`, non-blocking `restore_space_layout_async`, toggleable `(i)` guide card, and 3-column Quick Template wireframes (`50/50`, `3×`, `65/35`).
- **Unified Ecosystem Design System, Accessibility & Independent Dock Rounding** (`glass_core::{config, widgets}`, `glass_gfx::{theme, components}`, `glass_dock`, `glass_topbar`, `glass_spotlight`, `glass_launchpad`, `glass_widgets`, `glass_settings_ui`): added `CornerPreset` (`Sharp`, `Balanced`, `MacOS`, `Liquid`), `theme.radius_scale`, `theme.dock_sync_radius` (default `false`), concentric `RadiiTokens` helpers, `GlassSurfaceLevel`, live Windows **High Contrast** (`SPI_GETHIGHCONTRAST` + `GetSysColor`) and **Reduced Transparency** (`EnableTransparency == 0`) support, clean-room `16×16` SMTC cover dominant accent extraction, and per-app audio output route selector in the Sound flyout.
- **Standard Windows PE Metadata & Application Manifest** (`crates/app/build.rs`): embedded spec-compliant `RT_VERSION` (`VS_VERSION_INFO` synced from `Cargo.toml`) and `RT_MANIFEST` (`asInvoker`, Windows 10/11 `supportedOS`, `PerMonitorV2` DPI awareness, `longPathAware`) directly via the COFF `.rsrc` builder (zero external tools, GNU + MSVC parity) to improve Windows metadata legitimacy and reduce `Defender !ml` false positives.
- **Pinned Dock Bottom Space Reservation & Windows Taskbar Controls** (`glass_core::config`, `glass_win_shell::appbar`, `glass_dock`, `glass_topbar`, `glass_settings_ui`): added `BottomAppBarGuard` (`ABE_BOTTOM`) and **Reserve bottom screen space** (`dock.reserve_work_area`, default `true`), **Enable Dock** / **Enable Top Bar** toggles hoisted to tab tops (plus **Disable Dock** / **Disable Top Bar** context menu items), Windows Taskbar settings when Dock is disabled, and opt-in per-user HKCU Desktop right-click Settings shortcut.
- **Hardware-Aware First-Run Setup Preset & What's New System** (`glass_core::{preset, whats_new, config}`, `glass_win_shell::system_ops`, `glass_settings_ui::{first_run, whats_new_modal, tabs}`, `glass_app`): detects `DesktopPc` / `Laptop` / `LowResource` in `<5 ms` (including wired Ethernet detection, zero Location prompt) with a native Setup modal and reusable post-update **What's New** popup + minimal `NEW` badges.
- **Clickable Startup Update Notification & Retry** (`glass_powertools::toast`, `glass_settings_ui`, `glass_app`): macOS-style clickable top-corner glass banner (9 s duration, pauses on hover, frees GPU surface on dismiss) opening Settings → Updates & About with discovered `ReleaseInfo` preloaded, plus polite offline boot retry delays (`4 s` → `20 s` → `60 s`).
- **25-Language Localization & Search/Draft Integration** (`crates/core/src/i18n_catalog_extra.rs`, `crates/settings_ui/src/{draft.rs, search.rs}`): full 25-language translations (including Arabic RTL) across all new controls, clarified **Touchpad haptics (Force-Pad)** copy, and scrubbed stray third-party wording (`FancyZones` → `Window Snap Zones`, etc.).

### Changed
- **Ultra-Low-CPU Equalizer & Exact Analytical Springs** (`glass_core::spring`, `glass_gfx::motion`, `glass_win_shell::audio_viz`, `glass_topbar::{bar, notch_island}`, `glass_app`, workspace-wide):
  - Replaced semi-implicit Euler stepping in `Spring::step(dt)` with an exact closed-form analytical damped harmonic oscillator solver in `f64` precision (consistent dynamics across frame rates), lowered `dt` clamp floor to `0.0002 s`, and moved Glass Island animation into the unified `DwmFlush()` VSync loop.
  - Decoupled equalizer redraws from the main `DwmFlush()` loop (`TIMER_EQ_TICK_ID` at `55 ms` / ~18 FPS, dirty-check threshold `0.015` skipping silent frames) and shrank the WASAPI loopback Goertzel analyzer to zero-copy 256-sample `~12 kHz` ring indexing (`AGC_FLOOR = 0.012`, `NOISE_GATE_RAW = 0.0015`, `powf(0.62)`, `100 ms` buffer w/ fallback, `48 ms` sleep, silence skip, `THREAD_PRIORITY_BELOW_NORMAL`).
- **VisionOS Liquid Glass, Control Center Carousel, Spring Animations & Unified Minimalist Icon** (`glass_gfx::{theme, components, popover, icons_vec}`, `glass_topbar::{control_center, flyouts, weather_flyout, media_banner}`, `glass_powertools::notif_banner`, `glass_dock::window`, `glass_settings_ui::{first_run, whats_new_modal}`, `glass_app::build`, `assets/icon.svg`): unified +15-20% clearer translucent glass (`blur_sigma = 26.0`, inner refraction bevel & top Fresnel glint while preserving solid High Contrast & Reduced Transparency); restored default 2-page Control Center tile carousel with decluttered footer + hover tooltips; added zero-idle spring entrance/exit on Notification Banners, Media Banner & TopBar flyouts; refined minimalist GlassShell icon across Windows tray (`APP_ICON_RES_ID`), modals, `build.rs`, `icons_vec.rs`, and `assets/icon.svg`.
- **Tests**: expanded workspace unit test suite to **365 passing tests** (`glass_win_shell` 132, `glass_core` 83, `glass_gfx` 36, `glass_topbar` 36, `glass_dock` 24, `glass_powertools` 24, `glass_settings_ui` 17, `glass_widgets` 9, `glass_launchpad` 3, `glass_shell` 1, `glass_spotlight` 0; calc tests live in `glass_core`), with `cargo clippy --workspace --all-targets -- -D warnings` clean.

### Fixed
- **Windows Startup / Autostart Reliability & Zero-Trace Clean Uninstall** (`glass_win_shell::{system_ops, taskbar}`, `glass_app`): verified `StartupApproved\Run` + executable path on disk in `is_autostart_enabled()` / `diagnose_autostart_status()`, waited for Explorer's real `Shell_TrayWnd` on logon, and removed `StartupApproved\Run\GlassShell`, `DesktopBackground\Shell\GlassShellSettings`, `Data/identity`, and `portable.mode` during `clean_uninstall()`.
- **Phantom Bottom Space & Taskbar Safety** (`glass_win_shell::{taskbar, watchdog, appbar}`, `glass_dock::window`): temporarily enabled `ABS_AUTOHIDE` while hiding the non-auto-hide taskbar (recording and restoring the original flag on exit/panic/watchdog recovery), and immediately restored the taskbar whenever `dock.enabled = false`.
- **Universal Dock App Deduplication & Crisp UWP Icons** (`glass_win_shell::{windows_tracker, icons}`, `glass_dock::{model, renderer}`): resolved UWP `ApplicationFrameHost.exe` child PIDs, `.lnk` targets, Squirrel `--processStart`, `GetApplicationUserModelId` (`shell:AppsFolder\<AUMID>`), enclosing parent-process grouping (e.g. `steam.exe` ↔ `steamwebhelper.exe`), and strict dedicated nested install subtrees; extracted packaged UWP icons (e.g. Windows Settings) via AUMID with a 3-attempt timed retry cache; fixed vanishing unpinned running apps.
- **Quick Look (`Space`), TopBar Tray Symmetry & Backdrop Clip Fixes** (`glass_powertools::quick_look`, `glass_topbar::bar`): fixed `WM_APP + 245` collision (`WM_APP + 250..=252`), added Win11 tabbed Explorer `IFolderView` selection resolution and OneDrive-redirected Desktop support via `SHGetKnownFolderPath`; fixed asymmetrical left blank padding in the expanded hidden-tray pill (`compute_tray_overflow_width_dip`); fixed TopBar backdrop slide/height clip and tray Dock re-enable.
- **Energy Saver Blur, Overlay Frames & Frozen Update Spinner** (`glass_core::config`, `glass_win_shell::system_ops`, `glass_powertools::{glass_island, layout_indicator, notif_banner}`, `glass_settings_ui`, `glass_app`): fixed inverted **Disable blur on power savings** direction (`AppConfig::effective_blur` + `GUID_POWER_SAVING_STATUS`), fixed missing `frame.finish_immediate(surface)` calls and dropped startup callbacks, fixed frozen update spinner / indeterminate progress with **Restart & Install** transition.
- **Security, COM/WinRT & `break-ui` Hardening** (workspace-wide): added outbound host/non-public IP egress guard (`net_guard.rs`), EcoQoS + display/session power-pause hooks, DWM timing fallback, safe `icons.rs` reparse/UNC/device checks (keeping local WindowsApps/WOF/hydrated OneDrive/Scoop allowances), event-driven webcam monitoring via `IMFSensorActivityMonitor`, per-monitor `AutoPauseDebouncer` + Win11 24H2+ Raised Desktop attachment, safe `AudioPolicyConfig` per-app audio output routing (`msedgewebview2.exe` parent walk), verified off-UI-thread window placement (`SendMessageTimeoutW` + `(PID, TID)` + `SWP_ASYNCWINDOWPOS`), opt-in DPAPI-encrypted clipboard history (`Data/clipboard.dat` + `Data/clips`, privacy format exclusion, `write_volatile` zeroization), `CoIncrementMTAUsage` fixing WinRT `FactoryCache` unload crashes, offline `Windows.Media.Ocr`, lazy MTA Precision Haptic Touchpad feedback, and `break-ui` layout/truncation/RTL/DPI fixes across Quick Look, Spotlight, Sound flyout, Settings Center, and all 11 desktop widgets.
- **Glass Island Notch Visual, Hitbox, Artwork & Animation Fixes** (`glass_topbar::{notch_island, bar}`): fixed `WM_LBUTTONUP` fall-through (`notch_consumed_down`), deep obsidian frosted glass (`compute_obsidian_notch_bg`), crisp centered album artwork crop with `3 s` retry cooldown, steady Expanded backing height (zero mid-animation swapchain stutter), `210 ms` hover-leave grace delay, tactile button press feedback, cached D2D geometries, and snap-collapse on fullscreen/edit/right-click.

## [1.0.1] - 2026-12-17

### Fixed
- **Spotify & Media Player Detection** (`glass_win_shell::media_session`, `glass_topbar::bar`): fixed a bug where Spotify (and other desktop players launched before playback) was not detected until another browser player such as Edge triggered a session change. `MediaSessionService` now subscribes to push events across **all** SMTC sessions, registers a Core Audio `IAudioSessionNotification` wake-up hook, shares a unified WASAPI fallback with `"Artist - Title"` parsing for Spotify, fixes session priority ranking in `query_primary_media_with_artwork`, and matches Microsoft Store Spotify AUMIDs for media controls/seeking.
- **Notifications Widget UI-Thread Responsiveness** (`glass_widgets`): moved media session queries off the UI render path into a non-blocking background fetch.
- **Duplicate Grid Size Labels & Settings Layout Overlap** (`glass_widgets`): eliminated duplicated `(1×1)` size labels in Widget Settings, Add Widget Gallery, and context menus, and replaced fixed heights with dynamic scrollable layout so controls never overlap the footer.
- **Pre-Release Stability, Security & Rendering Hardening** (workspace-wide): fixed a `f32::clamp(min > max)` / `NaN` crash in the Weather widget forecast bar and non-finite guards in the TopBar Weather flyout and `i18n` temperature/date formatters; removed a copy-pasted Weather sky-gradient overlay from Battery and Notifications widgets; fixed embedded application icon loading (`MAKEINTRESOURCEW(1)` instead of `0x2`) across Dock, TopBar, Settings, and About windows; eliminated double-VSync in TopBar flyouts (`finish_immediate`); sanitized restored `control_center.custom_apps` and `widgets.items[].photo_path` and fixed a UTF-8 char-boundary panic during backup pruning; disabled automatic WinHTTP redirects with RAII handle cleanup on Open-Meteo requests; hardened `IPolicyConfig` vtable checks, made `ComApartmentGuard` `!Send + !Sync`, and eliminated `RefCell` borrows held across STA COM and `SetWindowPos` / `SWP_SHOWWINDOW` in widgets and popups; replaced the synchronous `SHQueryUserNotificationState` call inside Grab & Move's `WH_MOUSE_LL` hook with a fast per-monitor rect check.

### Added & Improved
- **Unified Registry of 45+ Popular Media Players & Browsers** (`glass_win_shell::media_session`, `glass_win_shell::audio_mixer`, `glass_topbar::bar`): added built-in first-class support (pretty names, Store AUMID matching, WASAPI fallback with `"Artist - Title"` parsing, per-app Audio Mixer volume binding, window focus/restore, and TopBar `Controls / Previous / Next` menus) for Spotify, YouTube Music Desktop, Apple Music / iTunes, TIDAL, Deezer, Yandex Music, SoundCloud, Amazon Music, Qobuz, Cider, VK Music, Zvuk, Plexamp, Jellyfin / Feishin, Roon, Audible, Pocket Casts, AIMP, foobar2000, MusicBee, Winamp / WACUP, MediaMonkey, Dopamine, Strawberry / Clementine, Audacious, Audirvana, JRiver, Windows Media Player, VLC, mpv / mpv.net, PotPlayer, MPC-HC, MPC-BE, KMPlayer, GOM Player, SMPlayer / Haruna, Kodi, Stremio, Netflix / Prime Video / Disney+ / Twitch, and major browsers/messengers.
- **Custom Timer Input & Background Operation** (`glass_widgets`, `glass_app`): click the timer readout or **Custom** preset to enter any duration (`1s-24h`, supporting `MM:SS`, `HH:MM:SS`, and `1h 30m` / `15хв` / `45с` formats) in a draggable spring-animated Liquid Glass popup. Timers and stopwatches now run drift-free in the background across tabs and fullscreen apps, with a live background countdown badge and themed HUD toast on completion.
- **macOS-Style TopBar Weather Flyout & 25-Language Localization** (`glass_topbar::weather_flyout`, `glass_core`, `glass_gfx`, `glass_win_shell::weather`): redesigned main & search views with dynamic sky gradients, 3-column metrics card, 5-day Apple Weather temperature spectrum bars, auto-localized saved city names across all 25 languages, debounced live search, and typographic minus (`−`) temperature formatting.
- **Flagship Draggable Widget Modals & Upgraded Weather Widget** (`glass_widgets`): upgraded Widget Settings, Add Widget Gallery, and Note Editor (with `Ctrl+V` paste & `Ctrl+A`) to draggable, spring-animated Win11 Native Blur modals with adaptive frost scrims and `WM_DPICHANGED` support; upgraded Weather desktop widget with vector glyphs, sky tint, and gradient temperature range bars.

## [1.0.0] - 2026-12-15

### Added
- **Portable-First Native Architecture** (`glass_core::paths`, `glass_app`): single standalone `glass_shell.exe` written in pure Rust + Direct3D 11 + Direct2D + DirectComposition (zero Electron, zero DLL injection), automatic `portable.mode` detection, isolated `Data/{Config,Backups,Cache,Logs,Themes,Profiles}` and `Updates/` layout, plus `--portable`, `--data-dir`, `--check-portable`, `--version`, `--export`, `--import`, `--diagnostics`, and `--uninstall-self` CLI flags.
- **3-Zone TopBar Visual Drag & Drop Edit Mode** (`glass_topbar`, `glass_core::topbar_modules`, `glass_settings_ui`): interactive Left / Center / Right zone editing directly on the TopBar (`Customize Top Bar...`) and in Settings → Top Bar live preview with spring slot displacement, insertion markers, hidden/context module toggles, Reset/Done controls, and instant config persistence.
- **Smooth Expandable System Tray** (`glass_topbar`, `glass_win_shell::tray_reader`): spring-animated expand/collapse width with opacity clip-mask reveal and 180° rotating chevron, drag-across-arrow and right-click (`Hide under Arrow` / `Always Show in TopBar`) icon management persisted by stable app identity, and zero-DLL-injection tray mirroring.
- **Apple-Style Control Center, Flyouts & Bottom Dock** (`glass_topbar`, `glass_dock`): spring-physics Dock magnification, configurable Start button (with Win+X menu), live DWM window previews with media controls, OLE Drag & Drop pinning, smart fullscreen game auto-hide, adaptive TopBar tinting, UIA/curated Global Menu, and flyouts for Control Center (Wi-Fi, Bluetooth, DDC/CI & WMI Brightness, Audio Mixer, Night Light, HDR), Media Player, Battery, Calendar, Weather, and Power Menu.
- **Spotlight, Launchpad & 10 Zero-Overhead PowerTools** (`glass_spotlight`, `glass_launchpad`, `glass_powertools`): `Alt + Space` Spotlight with app/window search, inline math calculator, web search, and quick commands (including Bug Report & Diagnostics ZIP); fullscreen Launchpad with live search and click-empty-area dismissal; and 10 optional PowerTools (all OFF by default).
- **Flagship 13-Tab Inset Grouped Settings Center** (`glass_settings_ui`): macOS-style inset grouped lists, live cross-category search, 25 UI languages (including Arabic RTL) with OS auto-detection, live `WM_SETTINGCHANGE` System/Dark/Light theme sync, 8 accent presets, Per-Monitor DPI v2 & explicit Dock/TopBar monitor selectors, real Performance Profiles (`Low Resource` / `Balanced` / `High Quality`), and D3D11 WARP fallback.
- **In-App GitHub Feedback & Signed Update Center** (`glass_core::meta`, `glass_core::updater`, `glass_win_shell::updater_win`, `glass_settings_ui`): one-click **Report a Bug** (pre-filled GitHub issue template with version & Windows build), **Export Diagnostics (.zip)** with automatic Explorer file reveal, **Request Feature** / **Discussions** links, Changelog & Release Notes viewer, and HTTPS GitHub Releases updater with **SHA-256** + **ECDSA P-256** (`BCrypt` CNG) manifest signature verification and rollback recovery.
- **Portable Backup, System Footprint Center & Crash-Safe Recovery** (`glass_core::backup`, `glass_core::footprint`, `glass_win_shell::watchdog`): pure-Rust PKZIP Store + CRC-32 snapshots with `%GLASSSHELL_DIR%` normalization, transparent `manifest.toml` ownership tracking, verified registry cleanup with `.reg` backup, and RAII + panic-hook + external `--watchdog` taskbar/work-area restoration.
- **GitHub Release & CI/CD Pipeline** (`.github/`): automated Windows CI (`fmt`, `check`, `clippy -D warnings`, `test`, secret scan, portable smoke build), tag-triggered `v*.*.*` Release workflow with automated ECDSA P-256 manifest signing, and structured Bug Report / Feature Request issue templates.

## [0.3.0] - 2026-12-05

### Added
- Initial 10-crate native Win32 + Direct3D11 + Direct2D + DirectComposition shell with Bottom Dock, Top Finder Bar, Spotlight, Launchpad, PowerTools, Control Center, and Settings UI.
