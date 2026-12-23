//! Lightweight static desktop and laptop app profile catalog.
//!
//! Defines DPI-aware sampling offsets, sampling strategies, vivid-tint flags, and
//! AUMID/display-name metadata for 150+ popular Windows desktop, laptop OEM, and
//! system apps. Contains zero hardcoded RGB colors and allocates zero heap memory.

/// High-level functional group for an app profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AppProfileCategory {
    Browser,
    Messenger,
    Email,
    Gaming,
    Media,
    DevIde,
    Creative,
    OfficeNotes,
    WindowsSystem,
    LaptopOem,
    CloudUtility,
    Generic,
}

/// Top chrome sampling strategy for a foreground window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChromeSamplingStrategy {
    /// Custom client-rendered chrome (browsers, Electron, CEF, Qt, SDL, Unreal,
    /// WinUI 3, JetBrains, Adobe, OEM hubs): sample the live top pixel strip first,
    /// falling back to DWM caption / OS theme only if capture is blank or blocked.
    LiveStripFirst,
    /// Standard Win32 / DWM-drawn titlebar: prefer live pixel strip when visible,
    /// with DWM caption color as an immediate fallback when explicitly set.
    DwmOrLiveStrip,
}

/// Static chrome-sampling and identity profile for a known Windows application.
///
/// Never stores hardcoded RGB hex colors; live pixel strip capture determines the
/// true current theme color (including bright custom browser themes and OLED dark).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppChromeProfile {
    pub display_name: &'static str,
    pub exe_stems: &'static [&'static str],
    pub aumid_hints: &'static [&'static str],
    pub category: AppProfileCategory,
    pub strategy: ChromeSamplingStrategy,
    /// Horizontal skip from the window's left edge in DIP (skips logos, sidebars, menus).
    pub left_skip_dip: u16,
    /// Horizontal skip from the window's right edge in DIP (skips caption and toolbar buttons).
    pub right_skip_dip: u16,
    /// Vertical inset below the window's visible top edge in DIP (avoids 1px border/shadow/arcs).
    pub top_inset_dip: u16,
    /// Vertical strip height to sample in DIP.
    pub band_height_dip: u16,
    /// Always allow bright/vivid/saturated chrome themes without dark-mode clamping.
    pub allow_vivid_tint: bool,
    /// Weight upper chrome rows above lower rows (ideal for tabbed browsers).
    pub prefer_top_frame: bool,
    /// Allow falling back to DWM caption / OS theme when pixel capture is blank or blocked.
    pub allow_dwm_fallback: bool,
}

/// Default profile for unknown applications (safe DPI-aware insets avoiding borders and buttons).
pub const DEFAULT_APP_CHROME_PROFILE: AppChromeProfile = AppChromeProfile {
    display_name: "",
    exe_stems: &[],
    aumid_hints: &[],
    category: AppProfileCategory::Generic,
    strategy: ChromeSamplingStrategy::LiveStripFirst,
    left_skip_dip: 190,
    right_skip_dip: 190,
    top_inset_dip: 4,
    band_height_dip: 8,
    allow_vivid_tint: true,
    prefer_top_frame: false,
    allow_dwm_fallback: true,
};

const fn browser_profile(
    display_name: &'static str,
    exe_stems: &'static [&'static str],
    aumid_hints: &'static [&'static str],
    left_skip_dip: u16,
    right_skip_dip: u16,
) -> AppChromeProfile {
    AppChromeProfile {
        display_name,
        exe_stems,
        aumid_hints,
        category: AppProfileCategory::Browser,
        strategy: ChromeSamplingStrategy::LiveStripFirst,
        left_skip_dip,
        right_skip_dip,
        top_inset_dip: 2,
        band_height_dip: 5,
        allow_vivid_tint: true,
        prefer_top_frame: true,
        allow_dwm_fallback: true,
    }
}

const fn custom_chrome_profile(
    display_name: &'static str,
    exe_stems: &'static [&'static str],
    aumid_hints: &'static [&'static str],
    category: AppProfileCategory,
    left_skip_dip: u16,
    right_skip_dip: u16,
    top_inset_dip: u16,
    band_height_dip: u16,
) -> AppChromeProfile {
    AppChromeProfile {
        display_name,
        exe_stems,
        aumid_hints,
        category,
        strategy: ChromeSamplingStrategy::LiveStripFirst,
        left_skip_dip,
        right_skip_dip,
        top_inset_dip,
        band_height_dip,
        allow_vivid_tint: true,
        prefer_top_frame: false,
        allow_dwm_fallback: true,
    }
}

const fn standard_win32_profile(
    display_name: &'static str,
    exe_stems: &'static [&'static str],
    aumid_hints: &'static [&'static str],
    category: AppProfileCategory,
    left_skip_dip: u16,
    right_skip_dip: u16,
) -> AppChromeProfile {
    AppChromeProfile {
        display_name,
        exe_stems,
        aumid_hints,
        category,
        strategy: ChromeSamplingStrategy::DwmOrLiveStrip,
        left_skip_dip,
        right_skip_dip,
        top_inset_dip: 4,
        band_height_dip: 8,
        allow_vivid_tint: true,
        prefer_top_frame: false,
        allow_dwm_fallback: true,
    }
}

/// Static table of 150+ popular Windows desktop, laptop OEM, and system applications.
pub const APP_CHROME_PROFILES: &[AppChromeProfile] = &[
    // =========================================================================
    // 1. Browsers (16)
    // =========================================================================
    browser_profile(
        "Google Chrome",
        &["chrome"],
        &["chrome", "google chrome"],
        200,
        200,
    ),
    browser_profile(
        "Microsoft Edge",
        &["msedge"],
        &["msedge", "microsoft edge"],
        210,
        210,
    ),
    browser_profile(
        "Firefox",
        &["firefox"],
        &["firefox", "mozilla firefox", "308046b0af4a39cb"],
        200,
        200,
    ),
    browser_profile("Brave", &["brave"], &["brave"], 200, 200),
    browser_profile(
        "Opera",
        &["opera"],
        &["opera.browser", "operastable", "opera software", "opera"],
        200,
        200,
    ),
    browser_profile(
        "Opera GX",
        &["operagx", "opera_gx"],
        &["operagx", "opera gx", "opera_gx"],
        210,
        200,
    ),
    browser_profile("Vivaldi", &["vivaldi"], &["vivaldi"], 200, 200),
    browser_profile(
        "Arc",
        &["arc"],
        &["thebrowsercompany.arc", "arc browser", "arc"],
        220,
        190,
    ),
    browser_profile(
        "Zen Browser",
        &["zen"],
        &["app.zen_browser", "zen browser", "zen-browser", "zen"],
        220,
        190,
    ),
    browser_profile("Waterfox", &["waterfox"], &["waterfox"], 200, 200),
    browser_profile("Floorp", &["floorp"], &["floorp"], 200, 200),
    browser_profile("LibreWolf", &["librewolf"], &["librewolf"], 200, 200),
    browser_profile(
        "Tor Browser",
        &["torbrowser", "tor"],
        &["tor browser", "torproject"],
        200,
        200,
    ),
    browser_profile(
        "Yandex Browser",
        &["browser", "yandex"],
        &["yandex.browser", "yandex browser"],
        200,
        200,
    ),
    browser_profile("Chromium", &["chromium"], &["chromium"], 200, 200),
    browser_profile("Thorium", &["thorium"], &["thorium"], 200, 200),
    // =========================================================================
    // 2. Messengers (13)
    // =========================================================================
    custom_chrome_profile(
        "Telegram",
        &["telegram", "ayugram", "unigram"],
        &["telegram", "ayugram", "unigram"],
        AppProfileCategory::Messenger,
        190,
        180,
        4,
        8,
    ),
    custom_chrome_profile(
        "Discord",
        &["discord", "vesktop"],
        &["com.squirrel.discord.discord", "discord", "vesktop"],
        AppProfileCategory::Messenger,
        190,
        180,
        4,
        8,
    ),
    custom_chrome_profile(
        "Discord Canary",
        &["discordcanary"],
        &[
            "com.squirrel.discordcanary",
            "discordcanary",
            "discord canary",
        ],
        AppProfileCategory::Messenger,
        190,
        180,
        4,
        8,
    ),
    custom_chrome_profile(
        "Discord PTB",
        &["discordptb"],
        &["com.squirrel.discordptb", "discordptb", "discord ptb"],
        AppProfileCategory::Messenger,
        190,
        180,
        4,
        8,
    ),
    custom_chrome_profile(
        "WhatsApp",
        &["whatsapp"],
        &["5319275a.whatsappdesktop", "whatsapp"],
        AppProfileCategory::Messenger,
        190,
        180,
        4,
        8,
    ),
    custom_chrome_profile(
        "Signal",
        &["signal"],
        &["org.whispersystems.signal", "signal"],
        AppProfileCategory::Messenger,
        190,
        180,
        4,
        8,
    ),
    custom_chrome_profile(
        "Viber",
        &["viber"],
        &["viber"],
        AppProfileCategory::Messenger,
        190,
        180,
        4,
        8,
    ),
    custom_chrome_profile(
        "Slack",
        &["slack"],
        &["com.squirrel.slack", "slack"],
        AppProfileCategory::Messenger,
        200,
        190,
        4,
        8,
    ),
    custom_chrome_profile(
        "Microsoft Teams",
        &["ms-teams", "teams", "msteams"],
        &[
            "msteams",
            "ms-teams",
            "microsoft teams",
            "com.squirrel.teams",
        ],
        AppProfileCategory::Messenger,
        210,
        200,
        4,
        8,
    ),
    custom_chrome_profile(
        "Zoom",
        &["zoom"],
        &["zoom.us", "zoom workplace", "zoom"],
        AppProfileCategory::Messenger,
        190,
        190,
        4,
        8,
    ),
    custom_chrome_profile(
        "Element",
        &["element"],
        &["im.riot.app", "element desktop", "element.exe"],
        AppProfileCategory::Messenger,
        200,
        180,
        4,
        8,
    ),
    custom_chrome_profile(
        "Messenger",
        &["messenger"],
        &["facebook.317180b0bb486", "messenger"],
        AppProfileCategory::Messenger,
        190,
        180,
        4,
        8,
    ),
    custom_chrome_profile(
        "VK Messenger",
        &["vkmessenger", "vk_messenger", "vk messenger"],
        &["vkmessenger", "vk messenger", "vk.messenger"],
        AppProfileCategory::Messenger,
        190,
        180,
        4,
        8,
    ),
    // =========================================================================
    // 3. Email (6)
    // =========================================================================
    custom_chrome_profile(
        "Outlook",
        &["olk"],
        &["microsoft.outlookforwindows", "outlookforwindows", "olk"],
        AppProfileCategory::Email,
        210,
        210,
        4,
        8,
    ),
    custom_chrome_profile(
        "Outlook (Classic)",
        &["outlook"],
        &["microsoft.office.outlook", "outlook"],
        AppProfileCategory::Email,
        210,
        210,
        4,
        8,
    ),
    custom_chrome_profile(
        "Thunderbird",
        &["thunderbird"],
        &["thunderbird"],
        AppProfileCategory::Email,
        200,
        190,
        3,
        6,
    ),
    custom_chrome_profile(
        "Mailbird",
        &["mailbird"],
        &["mailbird"],
        AppProfileCategory::Email,
        200,
        190,
        4,
        8,
    ),
    custom_chrome_profile(
        "Spark",
        &["spark", "sparkdesktop"],
        &["readdle.spark", "spark desktop"],
        AppProfileCategory::Email,
        200,
        190,
        4,
        8,
    ),
    custom_chrome_profile(
        "eM Client",
        &["mailclient"],
        &["emclient", "em client", "mailclient"],
        AppProfileCategory::Email,
        200,
        190,
        4,
        8,
    ),
    // =========================================================================
    // 4. Gaming Launchers (15)
    // =========================================================================
    custom_chrome_profile(
        "Steam",
        &["steam", "steamwebhelper"],
        &["valve.steam", "steam"],
        AppProfileCategory::Gaming,
        220,
        220,
        5,
        10,
    ),
    custom_chrome_profile(
        "Epic Games Launcher",
        &["epicgameslauncher"],
        &["epicgameslauncher", "epic games"],
        AppProfileCategory::Gaming,
        240,
        200,
        5,
        10,
    ),
    custom_chrome_profile(
        "Riot Client",
        &["riotclientux", "riotclientservices", "riotclient"],
        &["riotclient", "riot games", "valorant", "league of legends"],
        AppProfileCategory::Gaming,
        200,
        190,
        5,
        10,
    ),
    custom_chrome_profile(
        "Battle.net",
        &["battle.net", "battlenet"],
        &["battle.net", "battlenet", "blizzard"],
        AppProfileCategory::Gaming,
        210,
        200,
        5,
        10,
    ),
    custom_chrome_profile(
        "EA App",
        &["eadesktop"],
        &["eadesktop", "electronicarts", "ea app"],
        AppProfileCategory::Gaming,
        210,
        190,
        5,
        10,
    ),
    custom_chrome_profile(
        "Ubisoft Connect",
        &["upc", "ubisoftconnect"],
        &["ubisoftconnect", "ubisoft connect"],
        AppProfileCategory::Gaming,
        210,
        190,
        5,
        10,
    ),
    custom_chrome_profile(
        "GOG Galaxy",
        &["galaxyclient"],
        &["gog.galaxy", "galaxyclient", "gog galaxy"],
        AppProfileCategory::Gaming,
        210,
        190,
        5,
        10,
    ),
    custom_chrome_profile(
        "Xbox",
        &["xboxpcapp", "xboxapp"],
        &["microsoft.gamingapp", "xboxpcapp", "xbox"],
        AppProfileCategory::Gaming,
        220,
        200,
        5,
        10,
    ),
    custom_chrome_profile(
        "Prism Launcher",
        &["prismlauncher"],
        &["prismlauncher", "prism launcher"],
        AppProfileCategory::Gaming,
        190,
        180,
        4,
        8,
    ),
    custom_chrome_profile(
        "Modrinth",
        &["modrinth", "modrinth_app", "modrinth app"],
        &["modrinth"],
        AppProfileCategory::Gaming,
        210,
        190,
        4,
        8,
    ),
    custom_chrome_profile(
        "CurseForge",
        &["curseforge"],
        &["curseforge"],
        AppProfileCategory::Gaming,
        210,
        190,
        4,
        8,
    ),
    custom_chrome_profile(
        "Playnite",
        &["playnite.desktopapp", "playnite.fullscreenapp", "playnite"],
        &["playnite"],
        AppProfileCategory::Gaming,
        200,
        190,
        4,
        8,
    ),
    custom_chrome_profile(
        "Heroic Games Launcher",
        &["heroic"],
        &["heroic"],
        AppProfileCategory::Gaming,
        220,
        190,
        4,
        8,
    ),
    custom_chrome_profile(
        "FACEIT",
        &["faceit"],
        &["faceit"],
        AppProfileCategory::Gaming,
        210,
        190,
        4,
        8,
    ),
    custom_chrome_profile(
        "GeForce NOW",
        &["geforcenow"],
        &["geforcenow", "geforce now"],
        AppProfileCategory::Gaming,
        200,
        190,
        4,
        8,
    ),
    // =========================================================================
    // 5. Media (17)
    // =========================================================================
    custom_chrome_profile(
        "Spotify",
        &["spotify"],
        &["spotifyab.spotifymusic", "spotify"],
        AppProfileCategory::Media,
        210,
        200,
        5,
        10,
    ),
    custom_chrome_profile(
        "Apple Music",
        &["applemusic"],
        &["appleinc.applemusicwin", "applemusic", "apple music"],
        AppProfileCategory::Media,
        210,
        190,
        4,
        8,
    ),
    custom_chrome_profile(
        "TIDAL",
        &["tidal"],
        &["tidal"],
        AppProfileCategory::Media,
        210,
        190,
        4,
        8,
    ),
    custom_chrome_profile(
        "YouTube Music",
        &["ytmdesktop", "youtube music", "pear-desktop", "ytmusic"],
        &["youtube music", "ytmdesktop", "ytmusic", "yt music"],
        AppProfileCategory::Media,
        200,
        190,
        4,
        8,
    ),
    custom_chrome_profile(
        "Deezer",
        &["deezer"],
        &["deezer"],
        AppProfileCategory::Media,
        200,
        190,
        4,
        8,
    ),
    standard_win32_profile(
        "VLC",
        &["vlc"],
        &["videolan.vlc", "vlc"],
        AppProfileCategory::Media,
        180,
        180,
    ),
    standard_win32_profile(
        "mpv",
        &["mpv", "mpvnet"],
        &["mpv.net", "mpv"],
        AppProfileCategory::Media,
        180,
        180,
    ),
    custom_chrome_profile(
        "PotPlayer",
        &[
            "potplayermini64",
            "potplayermini",
            "potplayer64",
            "potplayer",
        ],
        &["potplayer"],
        AppProfileCategory::Media,
        180,
        180,
        4,
        8,
    ),
    standard_win32_profile(
        "MPC-HC",
        &["mpc-hc64", "mpc-hc", "mpc-be64", "mpc-be"],
        &["mpc-hc", "mpc-be"],
        AppProfileCategory::Media,
        180,
        180,
    ),
    custom_chrome_profile(
        "Windows Media Player",
        &["microsoft.media.player", "wmplayer"],
        &["microsoft.zunemusic", "microsoft.media.player", "wmplayer"],
        AppProfileCategory::Media,
        190,
        180,
        4,
        8,
    ),
    custom_chrome_profile(
        "Plex",
        &["plex", "plex htpc"],
        &["plexinc", "plex media", "plex htpc", "plex"],
        AppProfileCategory::Media,
        200,
        190,
        4,
        8,
    ),
    custom_chrome_profile(
        "Kodi",
        &["kodi"],
        &["xbmcfoundation.kodi", "kodi"],
        AppProfileCategory::Media,
        200,
        190,
        4,
        8,
    ),
    standard_win32_profile(
        "foobar2000",
        &["foobar2000"],
        &["foobar2000", "foobar"],
        AppProfileCategory::Media,
        180,
        180,
    ),
    custom_chrome_profile(
        "AIMP",
        &["aimp"],
        &["aimp"],
        AppProfileCategory::Media,
        180,
        180,
        4,
        8,
    ),
    custom_chrome_profile(
        "MusicBee",
        &["musicbee"],
        &["musicbee"],
        AppProfileCategory::Media,
        190,
        180,
        4,
        8,
    ),
    custom_chrome_profile(
        "Yandex Music",
        &["yandexmusic", "yandex music"],
        &["yandexmusic", "yandex music", "яндекс музыка"],
        AppProfileCategory::Media,
        200,
        190,
        4,
        8,
    ),
    custom_chrome_profile(
        "SoundCloud",
        &["soundcloud"],
        &["soundcloud"],
        AppProfileCategory::Media,
        200,
        190,
        4,
        8,
    ),
    // =========================================================================
    // 6. Dev & IDEs (25)
    // =========================================================================
    custom_chrome_profile(
        "Visual Studio Code",
        &["code", "code - insiders"],
        &["microsoft.visualstudiocode", "visual studio code"],
        AppProfileCategory::DevIde,
        220,
        210,
        4,
        8,
    ),
    custom_chrome_profile(
        "Visual Studio",
        &["devenv"],
        &["visual studio", "devenv"],
        AppProfileCategory::DevIde,
        220,
        210,
        4,
        8,
    ),
    custom_chrome_profile(
        "Cursor",
        &["cursor"],
        &["com.todesktop.230313mzl4w4u92", "cursor"],
        AppProfileCategory::DevIde,
        220,
        210,
        4,
        8,
    ),
    custom_chrome_profile(
        "Windsurf",
        &["windsurf"],
        &["windsurf"],
        AppProfileCategory::DevIde,
        220,
        210,
        4,
        8,
    ),
    custom_chrome_profile(
        "Zed",
        &["zed"],
        &["dev.zed", "zed"],
        AppProfileCategory::DevIde,
        200,
        190,
        4,
        8,
    ),
    custom_chrome_profile(
        "Antigravity",
        &["antigravity"],
        &["antigravity"],
        AppProfileCategory::DevIde,
        220,
        210,
        4,
        8,
    ),
    custom_chrome_profile(
        "IntelliJ IDEA",
        &["idea64", "idea"],
        &["jetbrains.intellij", "intellij idea", "idea64"],
        AppProfileCategory::DevIde,
        220,
        210,
        4,
        8,
    ),
    custom_chrome_profile(
        "PyCharm",
        &["pycharm64", "pycharm"],
        &["jetbrains.pycharm", "pycharm"],
        AppProfileCategory::DevIde,
        220,
        210,
        4,
        8,
    ),
    custom_chrome_profile(
        "WebStorm",
        &["webstorm64", "webstorm"],
        &["jetbrains.webstorm", "webstorm"],
        AppProfileCategory::DevIde,
        220,
        210,
        4,
        8,
    ),
    custom_chrome_profile(
        "CLion",
        &["clion64", "clion"],
        &["jetbrains.clion", "clion"],
        AppProfileCategory::DevIde,
        220,
        210,
        4,
        8,
    ),
    custom_chrome_profile(
        "RustRover",
        &["rustrover64", "rustrover"],
        &["jetbrains.rustrover", "rustrover"],
        AppProfileCategory::DevIde,
        220,
        210,
        4,
        8,
    ),
    custom_chrome_profile(
        "Rider",
        &["rider64", "rider"],
        &["jetbrains.rider", "rider"],
        AppProfileCategory::DevIde,
        220,
        210,
        4,
        8,
    ),
    custom_chrome_profile(
        "GoLand",
        &["goland64", "goland"],
        &["jetbrains.goland", "goland"],
        AppProfileCategory::DevIde,
        220,
        210,
        4,
        8,
    ),
    custom_chrome_profile(
        "DataGrip",
        &["datagrip64", "datagrip"],
        &["jetbrains.datagrip", "datagrip"],
        AppProfileCategory::DevIde,
        220,
        210,
        4,
        8,
    ),
    custom_chrome_profile(
        "PhpStorm",
        &["phpstorm64", "phpstorm"],
        &["jetbrains.phpstorm", "phpstorm"],
        AppProfileCategory::DevIde,
        220,
        210,
        4,
        8,
    ),
    custom_chrome_profile(
        "RubyMine",
        &["rubymine64", "rubymine"],
        &["jetbrains.rubymine", "rubymine"],
        AppProfileCategory::DevIde,
        220,
        210,
        4,
        8,
    ),
    custom_chrome_profile(
        "Windows Terminal",
        &["windowsterminal", "wt"],
        &["microsoft.windowsterminal", "windows terminal"],
        AppProfileCategory::DevIde,
        200,
        190,
        2,
        6,
    ),
    standard_win32_profile(
        "PowerShell",
        &["powershell", "pwsh"],
        &["powershell", "pwsh"],
        AppProfileCategory::DevIde,
        180,
        180,
    ),
    custom_chrome_profile(
        "GitHub Desktop",
        &["githubdesktop"],
        &[
            "com.squirrel.githubdesktop",
            "github desktop",
            "githubdesktop",
        ],
        AppProfileCategory::DevIde,
        210,
        190,
        4,
        8,
    ),
    custom_chrome_profile(
        "Postman",
        &["postman"],
        &["com.squirrel.postman", "postman"],
        AppProfileCategory::DevIde,
        210,
        190,
        4,
        8,
    ),
    custom_chrome_profile(
        "Insomnia",
        &["insomnia"],
        &["insomnia"],
        AppProfileCategory::DevIde,
        200,
        190,
        4,
        8,
    ),
    custom_chrome_profile(
        "Docker Desktop",
        &["docker desktop"],
        &["docker.docker", "docker desktop"],
        AppProfileCategory::DevIde,
        210,
        190,
        4,
        8,
    ),
    standard_win32_profile(
        "DBeaver",
        &["dbeaver"],
        &["dbeaver"],
        AppProfileCategory::DevIde,
        190,
        180,
    ),
    standard_win32_profile(
        "Notepad++",
        &["notepad++"],
        &["notepad++"],
        AppProfileCategory::DevIde,
        180,
        180,
    ),
    custom_chrome_profile(
        "Sublime Text",
        &["sublime_text"],
        &["sublime_text", "sublime text"],
        AppProfileCategory::DevIde,
        190,
        180,
        4,
        8,
    ),
    // =========================================================================
    // 7. Creative (14)
    // =========================================================================
    custom_chrome_profile(
        "Figma",
        &["figma"],
        &["com.figma", "figma"],
        AppProfileCategory::Creative,
        210,
        200,
        3,
        6,
    ),
    custom_chrome_profile(
        "Adobe Photoshop",
        &["photoshop"],
        &["adobe.photoshop", "photoshop"],
        AppProfileCategory::Creative,
        220,
        200,
        4,
        8,
    ),
    custom_chrome_profile(
        "Adobe Illustrator",
        &["illustrator"],
        &["adobe.illustrator", "illustrator"],
        AppProfileCategory::Creative,
        220,
        200,
        4,
        8,
    ),
    custom_chrome_profile(
        "Adobe Premiere Pro",
        &["adobe premiere pro", "premiere"],
        &["adobe.premiere", "premiere pro"],
        AppProfileCategory::Creative,
        220,
        200,
        4,
        8,
    ),
    custom_chrome_profile(
        "Adobe After Effects",
        &["afterfx"],
        &["adobe.aftereffects", "after effects", "afterfx"],
        AppProfileCategory::Creative,
        220,
        200,
        4,
        8,
    ),
    custom_chrome_profile(
        "Adobe Lightroom",
        &["lightroom", "lightroomcc"],
        &["adobe.lightroom", "lightroom"],
        AppProfileCategory::Creative,
        210,
        200,
        4,
        8,
    ),
    custom_chrome_profile(
        "Blender",
        &["blender"],
        &["blender"],
        AppProfileCategory::Creative,
        220,
        200,
        4,
        8,
    ),
    custom_chrome_profile(
        "DaVinci Resolve",
        &["resolve"],
        &["blackmagicdesign.davinciresolve", "davinci resolve"],
        AppProfileCategory::Creative,
        210,
        190,
        4,
        8,
    ),
    custom_chrome_profile(
        "OBS Studio",
        &["obs64", "obs32", "obs"],
        &["obsproject", "obs studio"],
        AppProfileCategory::Creative,
        190,
        180,
        4,
        8,
    ),
    custom_chrome_profile(
        "Streamlabs Desktop",
        &["streamlabs desktop", "streamlabs obs"],
        &["streamlabs"],
        AppProfileCategory::Creative,
        200,
        190,
        4,
        8,
    ),
    standard_win32_profile(
        "Audacity",
        &["audacity"],
        &["audacity"],
        AppProfileCategory::Creative,
        180,
        180,
    ),
    custom_chrome_profile(
        "FL Studio",
        &["fl64", "fl"],
        &["image-line", "fl studio"],
        AppProfileCategory::Creative,
        220,
        200,
        4,
        8,
    ),
    custom_chrome_profile(
        "Ableton Live",
        &[
            "ableton live",
            "ableton live 12 suite",
            "ableton live 11 suite",
        ],
        &["ableton live", "ableton"],
        AppProfileCategory::Creative,
        210,
        190,
        4,
        8,
    ),
    standard_win32_profile(
        "GIMP",
        &["gimp-2.10", "gimp-3.0", "gimp"],
        &["gimp"],
        AppProfileCategory::Creative,
        180,
        180,
    ),
    // =========================================================================
    // 8. Office & Notes (12)
    // =========================================================================
    custom_chrome_profile(
        "Microsoft Word",
        &["winword"],
        &["microsoft.office.winword", "winword", "microsoft word"],
        AppProfileCategory::OfficeNotes,
        220,
        210,
        4,
        8,
    ),
    custom_chrome_profile(
        "Microsoft Excel",
        &["excel"],
        &["microsoft.office.excel", "microsoft excel"],
        AppProfileCategory::OfficeNotes,
        220,
        210,
        4,
        8,
    ),
    custom_chrome_profile(
        "Microsoft PowerPoint",
        &["powerpnt"],
        &["microsoft.office.powerpnt", "powerpoint", "powerpnt"],
        AppProfileCategory::OfficeNotes,
        220,
        210,
        4,
        8,
    ),
    custom_chrome_profile(
        "OneNote",
        &["onenote", "onenoteim"],
        &["microsoft.office.onenote", "onenote"],
        AppProfileCategory::OfficeNotes,
        210,
        200,
        4,
        8,
    ),
    custom_chrome_profile(
        "Notion",
        &["notion"],
        &["notion.id", "notion"],
        AppProfileCategory::OfficeNotes,
        220,
        190,
        4,
        8,
    ),
    custom_chrome_profile(
        "Obsidian",
        &["obsidian"],
        &["md.obsidian", "obsidian"],
        AppProfileCategory::OfficeNotes,
        220,
        200,
        4,
        8,
    ),
    custom_chrome_profile(
        "Logseq",
        &["logseq"],
        &["logseq"],
        AppProfileCategory::OfficeNotes,
        200,
        190,
        4,
        8,
    ),
    custom_chrome_profile(
        "Anytype",
        &["anytype"],
        &["anytype"],
        AppProfileCategory::OfficeNotes,
        210,
        190,
        4,
        8,
    ),
    standard_win32_profile(
        "LibreOffice",
        &["soffice.bin", "soffice"],
        &["libreoffice", "soffice"],
        AppProfileCategory::OfficeNotes,
        190,
        180,
    ),
    custom_chrome_profile(
        "ONLYOFFICE",
        &["desktopeditors"],
        &["onlyoffice", "desktopeditors"],
        AppProfileCategory::OfficeNotes,
        210,
        190,
        3,
        6,
    ),
    custom_chrome_profile(
        "Adobe Acrobat",
        &["acrobat", "acrord32"],
        &["adobe.acrobat", "acrobat", "acrord32"],
        AppProfileCategory::OfficeNotes,
        210,
        200,
        4,
        8,
    ),
    standard_win32_profile(
        "SumatraPDF",
        &["sumatrapdf"],
        &["sumatrapdf"],
        AppProfileCategory::OfficeNotes,
        180,
        180,
    ),
    // =========================================================================
    // 9. Windows System Apps (15)
    // =========================================================================
    custom_chrome_profile(
        "File Explorer",
        &["explorer"],
        &[
            "microsoft.windows.explorer",
            "windows.immersivecontrolpanel.explorer",
        ],
        AppProfileCategory::WindowsSystem,
        200,
        190,
        2,
        6,
    ),
    custom_chrome_profile(
        "Settings",
        &["systemsettings"],
        &["windows.immersivecontrolpanel", "systemsettings"],
        AppProfileCategory::WindowsSystem,
        200,
        190,
        4,
        8,
    ),
    custom_chrome_profile(
        "Task Manager",
        &["taskmgr"],
        &["taskmgr", "task manager"],
        AppProfileCategory::WindowsSystem,
        200,
        190,
        4,
        8,
    ),
    custom_chrome_profile(
        "Notepad",
        &["notepad"],
        &["microsoft.windowsnotepad", "notepad"],
        AppProfileCategory::WindowsSystem,
        190,
        180,
        2,
        6,
    ),
    custom_chrome_profile(
        "Calculator",
        &["calculatorapp", "calc"],
        &["microsoft.windowscalculator", "calculatorapp"],
        AppProfileCategory::WindowsSystem,
        160,
        160,
        4,
        8,
    ),
    custom_chrome_profile(
        "Paint",
        &["mspaint"],
        &["microsoft.paint", "mspaint"],
        AppProfileCategory::WindowsSystem,
        190,
        180,
        4,
        8,
    ),
    custom_chrome_profile(
        "Snipping Tool",
        &["snippingtool", "screensketch"],
        &[
            "microsoft.screensketch",
            "snippingtool",
            "snipping tool",
            "ножницы",
        ],
        AppProfileCategory::WindowsSystem,
        190,
        180,
        4,
        8,
    ),
    custom_chrome_profile(
        "Windows Security",
        &["sechealthui"],
        &[
            "microsoft.sechealthui",
            "windows.systemtoast.securityandmaintenance",
            "windows defender",
            "windows security",
            "безопасность windows",
        ],
        AppProfileCategory::WindowsSystem,
        200,
        190,
        4,
        8,
    ),
    custom_chrome_profile(
        "Windows Update",
        &["usoclient", "windowsupdate"],
        &[
            "windows.systemtoast.windowsupdate",
            "windows update",
            "usoclient",
        ],
        AppProfileCategory::WindowsSystem,
        190,
        180,
        4,
        8,
    ),
    custom_chrome_profile(
        "Microsoft Store",
        &["winstore.app"],
        &["microsoft.windowsstore", "winstore.app", "microsoft store"],
        AppProfileCategory::WindowsSystem,
        210,
        190,
        4,
        8,
    ),
    custom_chrome_profile(
        "Clock",
        &["time", "windowsalarms"],
        &["microsoft.windowsalarms", "windowsalarms", "часы"],
        AppProfileCategory::WindowsSystem,
        190,
        180,
        4,
        8,
    ),
    custom_chrome_profile(
        "Phone Link",
        &["phoneexperiencehost", "yourphone"],
        &["microsoft.yourphone", "phoneexperiencehost", "phone link"],
        AppProfileCategory::WindowsSystem,
        200,
        190,
        4,
        8,
    ),
    standard_win32_profile(
        "Control Panel",
        &["control"],
        &["microsoft.windows.controlpanel", "control panel"],
        AppProfileCategory::WindowsSystem,
        190,
        180,
    ),
    standard_win32_profile(
        "Device Manager",
        &["devmgmt", "mmc"],
        &["devmgmt", "device manager"],
        AppProfileCategory::WindowsSystem,
        190,
        180,
    ),
    standard_win32_profile(
        "Disk Management",
        &["diskmgmt"],
        &["diskmgmt", "disk management"],
        AppProfileCategory::WindowsSystem,
        190,
        180,
    ),
    // =========================================================================
    // 10. Laptop OEM & Drivers (14)
    // =========================================================================
    custom_chrome_profile(
        "Acer PredatorSense",
        &["predatorsense", "pslauncher", "predatorsenseui"],
        &["acerincorporated.predatorsense", "predatorsense"],
        AppProfileCategory::LaptopOem,
        210,
        200,
        5,
        10,
    ),
    custom_chrome_profile(
        "Acer Care Center",
        &["carecenter", "acercarecenter", "accstd"],
        &[
            "acerincorporated.acercarecenter",
            "acercarecenter",
            "acer care center",
        ],
        AppProfileCategory::LaptopOem,
        200,
        190,
        4,
        8,
    ),
    custom_chrome_profile(
        "ASUS Armoury Crate",
        &["armourycrate", "armourycrate.usersession"],
        &["b9ecedic.armourycrate", "armourycrate", "armoury crate"],
        AppProfileCategory::LaptopOem,
        220,
        200,
        5,
        10,
    ),
    custom_chrome_profile(
        "MyASUS",
        &["myasus"],
        &["b9ecedic.myasus", "myasus"],
        AppProfileCategory::LaptopOem,
        210,
        190,
        4,
        8,
    ),
    custom_chrome_profile(
        "Lenovo Vantage",
        &["lenovovantage", "vantage"],
        &[
            "e046963f.lenovocompanion",
            "lenovovantage",
            "lenovo vantage",
        ],
        AppProfileCategory::LaptopOem,
        210,
        190,
        4,
        8,
    ),
    custom_chrome_profile(
        "HP OMEN Gaming Hub",
        &["omengaminghub", "omencommandcenter"],
        &["ad2f1837.omencommandcenter", "omengaminghub", "hp omen"],
        AppProfileCategory::LaptopOem,
        220,
        200,
        5,
        10,
    ),
    custom_chrome_profile(
        "Dell SupportAssist",
        &["supportassist", "supportassistui"],
        &["dellinc.supportassist", "supportassist"],
        AppProfileCategory::LaptopOem,
        200,
        190,
        4,
        8,
    ),
    custom_chrome_profile(
        "MSI Center",
        &["msicenter", "msi.centralserver", "dragoncenter"],
        &[
            "9426micro-starinternational.msicenter",
            "msicenter",
            "msi center",
        ],
        AppProfileCategory::LaptopOem,
        210,
        200,
        5,
        10,
    ),
    custom_chrome_profile(
        "NVIDIA App",
        &[
            "nvidia app",
            "nvcontainer",
            "nvidia overlay",
            "nvidia share",
        ],
        &[
            "nvidiacorp",
            "nvidia app",
            "nvidia overlay",
            "geforce experience",
        ],
        AppProfileCategory::LaptopOem,
        210,
        200,
        5,
        10,
    ),
    custom_chrome_profile(
        "AMD Software: Adrenalin Edition",
        &["radeonsoftware", "amdrsserv"],
        &[
            "advancedmicrodevices",
            "radeonsoftware",
            "amd software",
            "adrenalin",
        ],
        AppProfileCategory::LaptopOem,
        220,
        200,
        5,
        10,
    ),
    custom_chrome_profile(
        "Intel Arc Control",
        &["arccontrol", "intelgraphicssoftware", "igcc"],
        &[
            "appup.intelgraphicsexperience",
            "intelgraphicssoftware",
            "arccontrol",
            "intel arc",
        ],
        AppProfileCategory::LaptopOem,
        210,
        190,
        4,
        8,
    ),
    custom_chrome_profile(
        "Razer Synapse",
        &[
            "razer synapse 3",
            "razersynapse",
            "razersynapse3",
            "razerappengine",
        ],
        &["razer.synapse", "razersynapse", "razer synapse"],
        AppProfileCategory::LaptopOem,
        210,
        200,
        5,
        10,
    ),
    custom_chrome_profile(
        "Logitech G HUB",
        &["lghub", "lghub_system_tray"],
        &["logitech.ghub", "lghub", "logitech g hub"],
        AppProfileCategory::LaptopOem,
        210,
        200,
        5,
        10,
    ),
    custom_chrome_profile(
        "SteelSeries GG",
        &["steelseriesgg", "steelseriesggclient", "steelseriesengine"],
        &["steelseries", "steelseriesgg"],
        AppProfileCategory::LaptopOem,
        210,
        200,
        5,
        10,
    ),
    // =========================================================================
    // 11. Cloud & Utilities (18)
    // =========================================================================
    custom_chrome_profile(
        "OneDrive",
        &["onedrive"],
        &["microsoft.skydrive.desktop", "onedrive"],
        AppProfileCategory::CloudUtility,
        190,
        180,
        4,
        8,
    ),
    custom_chrome_profile(
        "Google Drive",
        &["googledrivefs", "googledrive"],
        &["googledrivefs", "google drive"],
        AppProfileCategory::CloudUtility,
        190,
        180,
        4,
        8,
    ),
    custom_chrome_profile(
        "Dropbox",
        &["dropbox"],
        &["dropbox"],
        AppProfileCategory::CloudUtility,
        190,
        180,
        4,
        8,
    ),
    custom_chrome_profile(
        "Proton VPN",
        &["protonvpn", "protonvpn.client"],
        &["protonvpn", "proton vpn"],
        AppProfileCategory::CloudUtility,
        200,
        190,
        4,
        8,
    ),
    standard_win32_profile(
        "WireGuard",
        &["wireguard"],
        &["wireguard"],
        AppProfileCategory::CloudUtility,
        180,
        180,
    ),
    custom_chrome_profile(
        "Bitwarden",
        &["bitwarden"],
        &["com.squirrel.bitwarden", "bitwarden"],
        AppProfileCategory::CloudUtility,
        200,
        190,
        4,
        8,
    ),
    custom_chrome_profile(
        "1Password",
        &["1password"],
        &["1password"],
        AppProfileCategory::CloudUtility,
        200,
        190,
        4,
        8,
    ),
    standard_win32_profile(
        "KeePassXC",
        &["keepassxc"],
        &["keepassxc"],
        AppProfileCategory::CloudUtility,
        180,
        180,
    ),
    standard_win32_profile(
        "Everything",
        &["everything", "everything64"],
        &["voidtools.everything", "everything.exe"],
        AppProfileCategory::CloudUtility,
        180,
        180,
    ),
    custom_chrome_profile(
        "ShareX",
        &["sharex"],
        &["sharex"],
        AppProfileCategory::CloudUtility,
        190,
        180,
        4,
        8,
    ),
    custom_chrome_profile(
        "PowerToys",
        &["powertoys", "powertoys.settings"],
        &["microsoft.powertoys", "powertoys"],
        AppProfileCategory::CloudUtility,
        200,
        190,
        4,
        8,
    ),
    standard_win32_profile(
        "qBittorrent",
        &["qbittorrent"],
        &["qbittorrent"],
        AppProfileCategory::CloudUtility,
        180,
        180,
    ),
    standard_win32_profile(
        "WinRAR",
        &["winrar"],
        &["winrar"],
        AppProfileCategory::CloudUtility,
        180,
        180,
    ),
    standard_win32_profile(
        "7-Zip",
        &["7zfm"],
        &["7-zip", "7zfm"],
        AppProfileCategory::CloudUtility,
        180,
        180,
    ),
    standard_win32_profile(
        "HWiNFO",
        &["hwinfo64", "hwinfo32"],
        &["hwinfo"],
        AppProfileCategory::CloudUtility,
        180,
        180,
    ),
    standard_win32_profile(
        "HWMonitor",
        &["hwmonitor", "cpuid.hwmonitor"],
        &["hwmonitor"],
        AppProfileCategory::CloudUtility,
        180,
        180,
    ),
    custom_chrome_profile(
        "Todoist",
        &["todoist"],
        &["todoist"],
        AppProfileCategory::OfficeNotes,
        200,
        190,
        4,
        8,
    ),
    custom_chrome_profile(
        "GlassShell",
        &["glass_shell", "glassshell"],
        &["glassshell", "glass_shell"],
        AppProfileCategory::CloudUtility,
        180,
        180,
        4,
        8,
    ),
];

/// Returns the total count of distinct app profiles in the static catalog.
#[inline]
pub const fn app_chrome_profile_count() -> usize {
    APP_CHROME_PROFILES.len()
}

/// Looks up the best chrome-sampling profile for `(exe_stem, class_name)`.
///
/// Falls back to class-based heuristics (Chromium, Mozilla, Unreal, SDL, Qt, JetBrains,
/// WinUI 3) and then [`DEFAULT_APP_CHROME_PROFILE`].
pub fn lookup_app_chrome_profile(exe_stem: &str, class_name: &str) -> AppChromeProfile {
    let exe = exe_stem.trim().to_ascii_lowercase();
    let exe_clean = exe.strip_suffix(".exe").unwrap_or(&exe);
    if !exe_clean.is_empty() {
        for profile in APP_CHROME_PROFILES {
            if profile.exe_stems.contains(&exe_clean) {
                return *profile;
            }
        }
        // Prefix match for versioned executable names like "ableton live 12" or "gimp-2.10.38".
        for profile in APP_CHROME_PROFILES {
            if profile
                .exe_stems
                .iter()
                .any(|stem| stem.len() >= 4 && exe_clean.starts_with(stem))
            {
                return *profile;
            }
        }
    }

    let cls = class_name.trim();
    if cls.eq_ignore_ascii_case("Chrome_WidgetWin_1")
        || cls.eq_ignore_ascii_case("MozillaWindowClass")
    {
        return AppChromeProfile {
            strategy: ChromeSamplingStrategy::LiveStripFirst,
            left_skip_dip: 200,
            right_skip_dip: 200,
            top_inset_dip: 2,
            band_height_dip: 6,
            prefer_top_frame: true,
            ..DEFAULT_APP_CHROME_PROFILE
        };
    }
    if cls.eq_ignore_ascii_case("UnrealWindow")
        || cls.eq_ignore_ascii_case("SDL_app")
        || cls.eq_ignore_ascii_case("vguiPopupWindow")
    {
        return AppChromeProfile {
            strategy: ChromeSamplingStrategy::LiveStripFirst,
            left_skip_dip: 220,
            right_skip_dip: 200,
            top_inset_dip: 5,
            band_height_dip: 10,
            ..DEFAULT_APP_CHROME_PROFILE
        };
    }
    if cls.eq_ignore_ascii_case("SunAwtFrame")
        || cls.eq_ignore_ascii_case("Qt5QWindowIcon")
        || cls.eq_ignore_ascii_case("Qt6QWindowIcon")
        || cls.eq_ignore_ascii_case("CabinetWClass")
        || cls.eq_ignore_ascii_case("CASCADIA_HOSTING_WINDOW_CLASS")
        || cls.eq_ignore_ascii_case("ApplicationFrameWindow")
    {
        return AppChromeProfile {
            strategy: ChromeSamplingStrategy::LiveStripFirst,
            left_skip_dip: 200,
            right_skip_dip: 190,
            top_inset_dip: 4,
            band_height_dip: 8,
            ..DEFAULT_APP_CHROME_PROFILE
        };
    }

    DEFAULT_APP_CHROME_PROFILE
}

fn hint_matches(haystack: &str, hint: &str) -> bool {
    if hint.is_empty() {
        return false;
    }
    let needs_boundary = hint.len() <= 5 && hint.bytes().all(|b| b.is_ascii_alphanumeric());
    if !needs_boundary {
        return haystack.contains(hint);
    }
    let bytes = haystack.as_bytes();
    let mut start = 0usize;
    while let Some(rel) = haystack[start..].find(hint) {
        let idx = start + rel;
        let end = idx + hint.len();
        let left_ok = idx == 0 || !bytes[idx - 1].is_ascii_alphanumeric();
        let right_ok = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
        if left_ok && right_ok {
            return true;
        }
        start = idx + 1;
    }
    false
}

/// Looks up a friendly profile by raw AUMID or display name text (case-insensitive match).
pub fn lookup_profile_by_aumid_or_name(
    raw_name: &str,
    aumid: &str,
) -> Option<&'static AppChromeProfile> {
    let combined = format!("{raw_name} {aumid}").to_ascii_lowercase();
    if combined.trim().is_empty() {
        return None;
    }
    // Prefer exact/longest hint match so "Discord Canary" beats "Discord" and "Opera GX" beats "Opera".
    let mut best: Option<(&'static AppChromeProfile, usize)> = None;
    for profile in APP_CHROME_PROFILES {
        for hint in profile.aumid_hints {
            if hint_matches(&combined, hint) {
                let score = hint.len();
                if best.map(|(_, s)| score > s).unwrap_or(true) {
                    best = Some((profile, score));
                }
            }
        }
    }
    best.map(|(p, _)| p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn catalog_covers_over_120_unique_apps_with_valid_insets() {
        assert!(
            app_chrome_profile_count() >= 120,
            "expected at least 120 app profiles, got {}",
            app_chrome_profile_count()
        );
        let mut names = HashSet::new();
        for p in APP_CHROME_PROFILES {
            assert!(!p.display_name.is_empty());
            assert!(
                !p.exe_stems.is_empty(),
                "missing exe_stems for {}",
                p.display_name
            );
            assert!(
                names.insert(p.display_name),
                "duplicate profile name: {}",
                p.display_name
            );
            assert!(
                p.allow_vivid_tint,
                "{} must allow vivid tints",
                p.display_name
            );
            assert!(
                p.top_inset_dip >= 2,
                "{} must skip 1px border",
                p.display_name
            );
            assert!(p.band_height_dip >= 4);
            assert!(p.left_skip_dip >= 150);
            assert!(p.right_skip_dip >= 150);
        }
    }

    #[test]
    fn resolves_browsers_gaming_and_oem_profiles() {
        let edge = lookup_app_chrome_profile("msedge", "Chrome_WidgetWin_1");
        assert_eq!(edge.display_name, "Microsoft Edge");
        assert!(edge.prefer_top_frame);
        assert!(edge.left_skip_dip >= 200);

        let epic = lookup_app_chrome_profile("EpicGamesLauncher.exe", "UnrealWindow");
        assert_eq!(epic.display_name, "Epic Games Launcher");
        assert!(epic.left_skip_dip >= 220);

        let steam = lookup_app_chrome_profile("steamwebhelper", "SDL_app");
        assert_eq!(steam.display_name, "Steam");
        assert!(steam.top_inset_dip >= 4);

        let omen = lookup_app_chrome_profile("OmenGamingHub", "");
        assert_eq!(omen.display_name, "HP OMEN Gaming Hub");
        assert_eq!(omen.category, AppProfileCategory::LaptopOem);

        let canary =
            lookup_profile_by_aumid_or_name("", "com.squirrel.DiscordCanary.DiscordCanary")
                .expect("should match Discord Canary");
        assert_eq!(canary.display_name, "Discord Canary");
    }
}
