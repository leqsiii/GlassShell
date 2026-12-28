# Privacy Policy

Last updated: 2026-12-25

This policy is for GlassShell, a desktop app for Windows made by one developer (leqsiii).

**In short:** GlassShell has no account, no ads, no analytics and no server of its own. What it reads on your PC stays on your PC.

## What GlassShell reads on your PC

GlassShell replaces parts of the Windows desktop, so it needs to see some of the things Windows shows there. It uses them only to draw its own windows.

| What | Why |
|---|---|
| Open windows, their titles and pictures | Dock, window previews and window switcher |
| Installed apps, recent items and names of files | Start menu, search and the menus of Dock apps |
| Your account name and picture | Start menu |
| Notifications of other apps, when notifications are on | Notification list, banners and the Glass Island |
| The song that plays now, and the sound level | Media controls and visualizer |
| Battery, network, Bluetooth and hardware state | Top Bar, Control Center and widgets |
| Bluetooth signals of earphones nearby | Battery level of AirPods and Beats; pause when an earbud comes out, if you turn it on |
| Charge of wireless devices over the last 7 days | Time left |
| Clipboard, only if you turn on Clipboard History | Clipboard History |

## What GlassShell saves

Settings, notes, timers, wallpapers you add, the charge history of wireless devices, your names for Bluetooth devices and a log file are saved in the data folder of the app. Settings shows this folder and can open it.

- Clipboard History is **off** by default. When it is on, it is encrypted for your Windows account. It skips content that password managers mark as private.
- The log hides user names and tokens.

Nothing from this folder is sent anywhere. A diagnostics file is created only when you ask for it, and you decide what to do with it.

## What goes to the internet

| Service | When | What it gets |
|---|---|---|
| [Open-Meteo](https://open-meteo.com/en/terms) | Only after you choose a city for the weather | The city name you search for, the coordinates of that city, your IP address |
| [LRCLIB](https://lrclib.net) | Only if you turn on song lyrics in Settings (off by default), for a music player | The title, the artist and the length of the song, your IP address |
| [lrcmux](https://lrcmux.dev) | With the same switch, only for a song LRCLIB has no lyrics for | The same: the title, the artist and the length of the song, your IP address |
| [GitHub](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement) | Portable version only: when it checks for updates or downloads one. You can turn the check off | Your IP address and the usual data of a web request |

The Microsoft Store version reads the notifications of other apps only if you turn this on in GlassShell and Windows allows it. You can change the permission in Windows Settings at any time.

GlassShell does not use your location. Windows 11 counts the list of nearby Wi-Fi networks as location data, so it may ask for this permission when you open the Wi-Fi window. If you say no, the rest of the program works as usual. The Microsoft Store version gets its updates from the Microsoft Store and does not contact GitHub.

A web search from the search window opens in your browser. From there the policy of your browser and of the search site applies.

## Sharing

I do not collect, sell or share your data. I do not have it.

## How to delete everything

- **Microsoft Store version:** uninstall GlassShell in Windows Settings. Windows deletes its data folder too.
- **Portable version:** use the uninstall button in Settings, or delete the folder of the app.

## Changes and contact

If this policy changes, the new text and its date will be on this page. Questions: open an issue on [GitHub](https://github.com/leqsiii/GlassShell/issues).
