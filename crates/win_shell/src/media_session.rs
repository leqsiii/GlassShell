use crate::com_guard::ComApartmentGuard;
use crate::system_ops::{media_next, media_play_pause, media_prev};
use crate::windows_tracker::{
    enumerate_app_windows, list_hidden_tray_windows, restore_window_from_tray,
};
use std::path::Path;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread;
use std::time::Duration;
use windows::core::implement;
use windows::Foundation::{EventRegistrationToken, TypedEventHandler};
use windows::Media::Control::{
    CurrentSessionChangedEventArgs, GlobalSystemMediaTransportControlsSession,
    GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus, MediaPropertiesChangedEventArgs,
    PlaybackInfoChangedEventArgs, SessionsChangedEventArgs,
};
use windows::Media::MediaPlaybackAutoRepeatMode;
use windows::Storage::Streams::{DataReader, IRandomAccessStreamReference};
use windows::Win32::Foundation::{FILETIME, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
    WICDecodeMetadataCacheOnLoad,
};
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, IAudioSessionControl, IAudioSessionManager2, IAudioSessionNotification,
    IAudioSessionNotification_Impl, IMMDeviceEnumerator, MMDeviceEnumerator,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL, CLSCTX_INPROC_SERVER};
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::Win32::UI::WindowsAndMessaging::{
    IsIconic, PostMessageW, SetForegroundWindow, ShowWindow, SW_RESTORE,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MediaRepeatMode {
    #[default]
    None,
    Track,
    List,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaControlCmd {
    TogglePlayPause,
    Next,
    Previous,
    ToggleShuffle,
    CycleRepeat,
}

/// Snapshot of a system media track (via Windows WinRT SMTC).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MediaTrackInfo {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub is_playing: bool,
    pub source_app: String,
    pub position_secs: u32,
    pub duration_secs: u32,
    pub shuffle_supported: bool,
    pub is_shuffle: bool,
    pub repeat_supported: bool,
    pub repeat_mode: MediaRepeatMode,
}

/// Decoded premultiplied BGRA8 album/video thumbnail `(width, height, bgra_bytes)`.
pub type MediaThumbnail = (u32, u32, Vec<u8>);

static MEDIA_ARTWORK_MAX_PX: AtomicU32 = AtomicU32::new(128);
static MEDIA_MAX_SESSIONS: AtomicUsize = AtomicUsize::new(4);

/// Configures runtime bounds for decoded SMTC album artwork resolution (`64..=192` px)
/// and maximum returned concurrent media sessions (`1..=8`).
pub fn set_media_memory_limits(max_art_px: u32, max_sessions: usize) {
    MEDIA_ARTWORK_MAX_PX.store(max_art_px.clamp(64, 192), Ordering::Relaxed);
    MEDIA_MAX_SESSIONS.store(max_sessions.clamp(1, 8), Ordering::Relaxed);
}

/// Returns `(max_artwork_px, max_sessions)` currently enforced for SMTC queries.
pub fn media_memory_limits() -> (u32, usize) {
    (
        MEDIA_ARTWORK_MAX_PX.load(Ordering::Relaxed),
        MEDIA_MAX_SESSIONS.load(Ordering::Relaxed),
    )
}

/// Full session item including optional decoded artwork for the Now Playing flyout.
#[derive(Debug, Clone)]
pub struct MediaSessionItem {
    pub info: MediaTrackInfo,
    pub thumbnail: Option<MediaThumbnail>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaAppKind {
    DedicatedAudio,
    DedicatedVideo,
    Browser,
    Messenger,
}

/// Declarative profile for a known desktop media player, streaming client, browser, or messenger.
/// Acts as the single source of truth for SMTC pretty names, Store AUMID matching, WASAPI fallback,
/// Audio Mixer volume binding, window focus, and TopBar media controls menu.
#[derive(Debug, Clone, Copy)]
pub struct MediaAppProfile {
    pub id: &'static str,
    pub display_name: &'static str,
    pub kind: MediaAppKind,
    pub exe_stems: &'static [&'static str],
    pub aumid_tokens: &'static [&'static str],
    pub idle_titles: &'static [&'static str],
    pub title_suffixes: &'static [&'static str],
    pub artist_dash_title: bool,
}

/// Unified registry of 45+ popular desktop music players, video players, streaming apps, browsers,
/// and messengers. More specific tokens (e.g. `yandexmusic`, `youtubemusic`) precede broader ones
/// (`yandex`, `chrome`).
pub static KNOWN_MEDIA_APPS: &[MediaAppProfile] = &[
    // --- Streaming Music Clients ---
    MediaAppProfile {
        id: "spotify",
        display_name: "Spotify",
        kind: MediaAppKind::DedicatedAudio,
        exe_stems: &["spotify"],
        aumid_tokens: &["spotifyab.spotifymusic", "spotify"],
        idle_titles: &["spotify", "spotify free", "spotify premium"],
        title_suffixes: &[" - Spotify"],
        artist_dash_title: true,
    },
    MediaAppProfile {
        id: "ytmusic",
        display_name: "YouTube Music",
        kind: MediaAppKind::DedicatedAudio,
        exe_stems: &[
            "youtube music",
            "youtubemusic",
            "ytmdesktop",
            "ytm",
            "pear-desktop",
        ],
        aumid_tokens: &[
            "com.github.th-ch.youtube-music",
            "youtubemusic",
            "ytmdesktop",
            "youtube music",
            "pear-desktop",
        ],
        idle_titles: &["youtube music", "ytmdesktop", "pear desktop"],
        title_suffixes: &[" - YouTube Music", " — YouTube Music"],
        artist_dash_title: true,
    },
    MediaAppProfile {
        id: "applemusic",
        display_name: "Apple Music",
        kind: MediaAppKind::DedicatedAudio,
        exe_stems: &["applemusic", "itunes"],
        aumid_tokens: &[
            "appleinc.applemusicwin",
            "applemusic",
            "apple music",
            "itunes",
        ],
        idle_titles: &["apple music", "itunes", "music"],
        title_suffixes: &[" - Apple Music", " - iTunes"],
        artist_dash_title: true,
    },
    MediaAppProfile {
        id: "tidal",
        display_name: "TIDAL",
        kind: MediaAppKind::DedicatedAudio,
        exe_stems: &["tidal", "tidalplayer"],
        aumid_tokens: &["tidal"],
        idle_titles: &["tidal"],
        title_suffixes: &[" - TIDAL", " — TIDAL"],
        artist_dash_title: true,
    },
    MediaAppProfile {
        id: "deezer",
        display_name: "Deezer",
        kind: MediaAppKind::DedicatedAudio,
        exe_stems: &["deezer"],
        aumid_tokens: &["deezer"],
        idle_titles: &["deezer"],
        title_suffixes: &[" - Deezer", " — Deezer"],
        artist_dash_title: true,
    },
    MediaAppProfile {
        id: "yandexmusic",
        display_name: "Яндекс Музыка",
        kind: MediaAppKind::DedicatedAudio,
        exe_stems: &["yandexmusic", "яндекс музыка"],
        aumid_tokens: &["yandexmusic", "yandex.music", "яндекс музыка"],
        idle_titles: &["яндекс музыка", "yandex music"],
        title_suffixes: &[" — Яндекс Музыка", " - Яндекс Музыка", " - Yandex Music"],
        artist_dash_title: true,
    },
    MediaAppProfile {
        id: "soundcloud",
        display_name: "SoundCloud",
        kind: MediaAppKind::DedicatedAudio,
        exe_stems: &["soundcloud"],
        aumid_tokens: &["soundcloud"],
        idle_titles: &["soundcloud"],
        title_suffixes: &[" - SoundCloud", " | SoundCloud"],
        artist_dash_title: true,
    },
    MediaAppProfile {
        id: "amazonmusic",
        display_name: "Amazon Music",
        kind: MediaAppKind::DedicatedAudio,
        exe_stems: &["amazon music", "amazonmusic"],
        aumid_tokens: &["amazonmusic", "amazon.music", "amazon music"],
        idle_titles: &["amazon music"],
        title_suffixes: &[" - Amazon Music"],
        artist_dash_title: true,
    },
    MediaAppProfile {
        id: "qobuz",
        display_name: "Qobuz",
        kind: MediaAppKind::DedicatedAudio,
        exe_stems: &["qobuz"],
        aumid_tokens: &["qobuz"],
        idle_titles: &["qobuz"],
        title_suffixes: &[" - Qobuz"],
        artist_dash_title: true,
    },
    MediaAppProfile {
        id: "cider",
        display_name: "Cider",
        kind: MediaAppKind::DedicatedAudio,
        exe_stems: &["cider"],
        aumid_tokens: &["cider"],
        idle_titles: &["cider"],
        title_suffixes: &[" - Cider", " — Cider"],
        artist_dash_title: true,
    },
    MediaAppProfile {
        id: "vkmusic",
        display_name: "VK Music",
        kind: MediaAppKind::DedicatedAudio,
        exe_stems: &["vkmusic"],
        aumid_tokens: &["vkmusic"],
        idle_titles: &["vk music", "vk музыка"],
        title_suffixes: &[" - VK Music"],
        artist_dash_title: true,
    },
    MediaAppProfile {
        id: "zvuk",
        display_name: "Звук",
        kind: MediaAppKind::DedicatedAudio,
        exe_stems: &["zvuk"],
        aumid_tokens: &["zvuk"],
        idle_titles: &["звук", "zvuk"],
        title_suffixes: &[" - Звук", " - Zvuk"],
        artist_dash_title: true,
    },
    MediaAppProfile {
        id: "plexamp",
        display_name: "Plexamp",
        kind: MediaAppKind::DedicatedAudio,
        exe_stems: &["plexamp", "plex", "plexhtpc"],
        aumid_tokens: &["plexamp", "plex"],
        idle_titles: &["plexamp", "plex"],
        title_suffixes: &[" - Plexamp", " - Plex"],
        artist_dash_title: true,
    },
    MediaAppProfile {
        id: "jellyfin",
        display_name: "Jellyfin",
        kind: MediaAppKind::DedicatedAudio,
        exe_stems: &["jellyfinmediaplayer", "feishin", "sonixd"],
        aumid_tokens: &["jellyfin", "feishin", "sonixd"],
        idle_titles: &["jellyfin media player", "jellyfin", "feishin", "sonixd"],
        title_suffixes: &[" - Jellyfin Media Player", " - Feishin"],
        artist_dash_title: true,
    },
    MediaAppProfile {
        id: "roon",
        display_name: "Roon",
        kind: MediaAppKind::DedicatedAudio,
        exe_stems: &["roon"],
        aumid_tokens: &["roon"],
        idle_titles: &["roon"],
        title_suffixes: &[" - Roon"],
        artist_dash_title: true,
    },
    MediaAppProfile {
        id: "audible",
        display_name: "Audible",
        kind: MediaAppKind::DedicatedAudio,
        exe_stems: &["audible"],
        aumid_tokens: &["audible"],
        idle_titles: &["audible"],
        title_suffixes: &[" - Audible"],
        artist_dash_title: false,
    },
    MediaAppProfile {
        id: "pocketcasts",
        display_name: "Pocket Casts",
        kind: MediaAppKind::DedicatedAudio,
        exe_stems: &["pocketcasts", "pocket casts"],
        aumid_tokens: &["pocketcasts", "pocket casts"],
        idle_titles: &["pocket casts"],
        title_suffixes: &[" - Pocket Casts"],
        artist_dash_title: false,
    },
    // --- Local Audio Players ---
    MediaAppProfile {
        id: "aimp",
        display_name: "AIMP",
        kind: MediaAppKind::DedicatedAudio,
        exe_stems: &["aimp", "aimp3", "aimp4", "aimp5"],
        aumid_tokens: &["aimp"],
        idle_titles: &["aimp"],
        title_suffixes: &[" - AIMP"],
        artist_dash_title: true,
    },
    MediaAppProfile {
        id: "foobar2000",
        display_name: "foobar2000",
        kind: MediaAppKind::DedicatedAudio,
        exe_stems: &["foobar2000"],
        aumid_tokens: &["foobar2000", "foobar"],
        idle_titles: &["foobar2000"],
        title_suffixes: &[" - foobar2000", " [foobar2000]"],
        artist_dash_title: true,
    },
    MediaAppProfile {
        id: "musicbee",
        display_name: "MusicBee",
        kind: MediaAppKind::DedicatedAudio,
        exe_stems: &["musicbee"],
        aumid_tokens: &["musicbee"],
        idle_titles: &["musicbee"],
        title_suffixes: &[" - MusicBee"],
        artist_dash_title: true,
    },
    MediaAppProfile {
        id: "winamp",
        display_name: "Winamp",
        kind: MediaAppKind::DedicatedAudio,
        exe_stems: &["winamp", "wacup"],
        aumid_tokens: &["winamp", "wacup"],
        idle_titles: &["winamp", "wacup"],
        title_suffixes: &[" - Winamp", " - WACUP"],
        artist_dash_title: true,
    },
    MediaAppProfile {
        id: "mediamonkey",
        display_name: "MediaMonkey",
        kind: MediaAppKind::DedicatedAudio,
        exe_stems: &["mediamonkey", "mediamonkeyengine", "mediamonkey5"],
        aumid_tokens: &["mediamonkey"],
        idle_titles: &["mediamonkey"],
        title_suffixes: &[" - MediaMonkey"],
        artist_dash_title: true,
    },
    MediaAppProfile {
        id: "dopamine",
        display_name: "Dopamine",
        kind: MediaAppKind::DedicatedAudio,
        exe_stems: &["dopamine"],
        aumid_tokens: &["dopamine"],
        idle_titles: &["dopamine"],
        title_suffixes: &[" - Dopamine"],
        artist_dash_title: true,
    },
    MediaAppProfile {
        id: "strawberry",
        display_name: "Strawberry",
        kind: MediaAppKind::DedicatedAudio,
        exe_stems: &["strawberry", "clementine"],
        aumid_tokens: &["strawberry", "clementine"],
        idle_titles: &["strawberry", "clementine"],
        title_suffixes: &[" - Strawberry", " - Clementine"],
        artist_dash_title: true,
    },
    MediaAppProfile {
        id: "audacious",
        display_name: "Audacious",
        kind: MediaAppKind::DedicatedAudio,
        exe_stems: &["audacious"],
        aumid_tokens: &["audacious"],
        idle_titles: &["audacious"],
        title_suffixes: &[" - Audacious"],
        artist_dash_title: true,
    },
    MediaAppProfile {
        id: "audirvana",
        display_name: "Audirvana",
        kind: MediaAppKind::DedicatedAudio,
        exe_stems: &["audirvana", "audirvanaorigin", "audirvanastudio"],
        aumid_tokens: &["audirvana"],
        idle_titles: &["audirvana", "audirvana studio", "audirvana origin"],
        title_suffixes: &[" - Audirvana"],
        artist_dash_title: true,
    },
    MediaAppProfile {
        id: "jriver",
        display_name: "JRiver Media Center",
        kind: MediaAppKind::DedicatedAudio,
        exe_stems: &["mediacenter", "jriver"],
        aumid_tokens: &["jriver", "mediacenter"],
        idle_titles: &["jriver media center", "media center"],
        title_suffixes: &[" - JRiver Media Center"],
        artist_dash_title: true,
    },
    MediaAppProfile {
        id: "windows_media_player",
        display_name: "Windows Media Player",
        kind: MediaAppKind::DedicatedAudio,
        exe_stems: &["wmplayer", "microsoft.media.player", "video.ui"],
        aumid_tokens: &[
            "microsoft.zunemusic",
            "microsoft.media.player",
            "microsoft.zunevideo",
            "wmplayer",
        ],
        idle_titles: &[
            "media player",
            "windows media player",
            "медиапроигрыватель",
            "медіапрогравач",
            "groove music",
            "movies & tv",
        ],
        title_suffixes: &[" - Media Player", " - Windows Media Player"],
        artist_dash_title: false,
    },
    // --- Video Players ---
    MediaAppProfile {
        id: "vlc",
        display_name: "VLC",
        kind: MediaAppKind::DedicatedVideo,
        exe_stems: &["vlc"],
        aumid_tokens: &["vlc"],
        idle_titles: &["vlc media player", "vlc"],
        title_suffixes: &[" - VLC media player"],
        artist_dash_title: false,
    },
    MediaAppProfile {
        id: "mpv",
        display_name: "mpv",
        kind: MediaAppKind::DedicatedVideo,
        exe_stems: &["mpv", "mpvnet"],
        aumid_tokens: &["mpvnet", "mpv"],
        idle_titles: &["mpv", "mpv.net"],
        title_suffixes: &[" - mpv", " - mpv.net"],
        artist_dash_title: false,
    },
    MediaAppProfile {
        id: "potplayer",
        display_name: "PotPlayer",
        kind: MediaAppKind::DedicatedVideo,
        exe_stems: &["potplayermini64", "potplayermini", "potplayer"],
        aumid_tokens: &["potplayer"],
        idle_titles: &["potplayer"],
        title_suffixes: &[" - PotPlayer"],
        artist_dash_title: false,
    },
    MediaAppProfile {
        id: "mpc_hc",
        display_name: "MPC-HC",
        kind: MediaAppKind::DedicatedVideo,
        exe_stems: &["mpc-hc64", "mpc-hc"],
        aumid_tokens: &["mpc-hc"],
        idle_titles: &["media player classic", "mpc-hc"],
        title_suffixes: &[" - MPC-HC"],
        artist_dash_title: false,
    },
    MediaAppProfile {
        id: "mpc_be",
        display_name: "MPC-BE",
        kind: MediaAppKind::DedicatedVideo,
        exe_stems: &["mpc-be64", "mpc-be"],
        aumid_tokens: &["mpc-be"],
        idle_titles: &["mpc-be"],
        title_suffixes: &[" - MPC-BE"],
        artist_dash_title: false,
    },
    MediaAppProfile {
        id: "kmplayer",
        display_name: "KMPlayer",
        kind: MediaAppKind::DedicatedVideo,
        exe_stems: &["kmplayer", "kmplayer64"],
        aumid_tokens: &["kmplayer"],
        idle_titles: &["kmplayer"],
        title_suffixes: &[" - KMPlayer"],
        artist_dash_title: false,
    },
    MediaAppProfile {
        id: "gom",
        display_name: "GOM Player",
        kind: MediaAppKind::DedicatedVideo,
        exe_stems: &["gom", "gom64"],
        aumid_tokens: &["gomplayer"],
        idle_titles: &["gom player"],
        title_suffixes: &[" - GOM Player"],
        artist_dash_title: false,
    },
    MediaAppProfile {
        id: "smplayer",
        display_name: "SMPlayer",
        kind: MediaAppKind::DedicatedVideo,
        exe_stems: &["smplayer", "haruna"],
        aumid_tokens: &["smplayer", "haruna"],
        idle_titles: &["smplayer", "haruna"],
        title_suffixes: &[" - SMPlayer", " - Haruna"],
        artist_dash_title: false,
    },
    MediaAppProfile {
        id: "kodi",
        display_name: "Kodi",
        kind: MediaAppKind::DedicatedVideo,
        exe_stems: &["kodi"],
        aumid_tokens: &["kodi"],
        idle_titles: &["kodi"],
        title_suffixes: &[" - Kodi"],
        artist_dash_title: false,
    },
    MediaAppProfile {
        id: "stremio",
        display_name: "Stremio",
        kind: MediaAppKind::DedicatedVideo,
        exe_stems: &["stremio", "stremio-shell-ng"],
        aumid_tokens: &["stremio"],
        idle_titles: &["stremio"],
        title_suffixes: &[" - Stremio"],
        artist_dash_title: false,
    },
    MediaAppProfile {
        id: "netflix",
        display_name: "Netflix",
        kind: MediaAppKind::DedicatedVideo,
        exe_stems: &["netflix"],
        aumid_tokens: &["4df9e0f8.netflix", "netflix"],
        idle_titles: &["netflix"],
        title_suffixes: &[" - Netflix"],
        artist_dash_title: false,
    },
    MediaAppProfile {
        id: "primevideo",
        display_name: "Prime Video",
        kind: MediaAppKind::DedicatedVideo,
        exe_stems: &["primevideo"],
        aumid_tokens: &["amazonvideo.primevideo", "primevideo"],
        idle_titles: &["prime video", "amazon prime video"],
        title_suffixes: &[" - Prime Video"],
        artist_dash_title: false,
    },
    MediaAppProfile {
        id: "disneyplus",
        display_name: "Disney+",
        kind: MediaAppKind::DedicatedVideo,
        exe_stems: &["disneyplus"],
        aumid_tokens: &["disneyplus"],
        idle_titles: &["disney+"],
        title_suffixes: &[" - Disney+"],
        artist_dash_title: false,
    },
    MediaAppProfile {
        id: "twitch",
        display_name: "Twitch",
        kind: MediaAppKind::DedicatedVideo,
        exe_stems: &["twitch"],
        aumid_tokens: &["twitch"],
        idle_titles: &["twitch"],
        title_suffixes: &[" - Twitch"],
        artist_dash_title: false,
    },
    // --- Browsers ---
    MediaAppProfile {
        id: "msedge",
        display_name: "Microsoft Edge",
        kind: MediaAppKind::Browser,
        exe_stems: &["msedge"],
        aumid_tokens: &["msedge", "microsoft.microsoftedge", "edge"],
        idle_titles: &["new tab", "новая вкладка", "нова вкладка", "microsoft edge"],
        title_suffixes: &[" - Personal - Microsoft\u{200B} Edge", " - Microsoft Edge"],
        artist_dash_title: false,
    },
    MediaAppProfile {
        id: "chrome",
        display_name: "Google Chrome",
        kind: MediaAppKind::Browser,
        exe_stems: &["chrome", "chromium"],
        aumid_tokens: &["chrome", "chromium"],
        idle_titles: &["new tab", "google chrome", "chromium"],
        title_suffixes: &[" - Google Chrome", " - Chromium"],
        artist_dash_title: false,
    },
    MediaAppProfile {
        id: "firefox",
        display_name: "Firefox",
        kind: MediaAppKind::Browser,
        exe_stems: &["firefox", "floorp", "waterfox", "librewolf"],
        aumid_tokens: &[
            "firefox",
            "308046b0af4a39cb",
            "e7cf176e110c211b",
            "floorp",
            "waterfox",
            "librewolf",
        ],
        idle_titles: &[
            "mozilla firefox",
            "firefox",
            "floorp",
            "waterfox",
            "librewolf",
        ],
        title_suffixes: &[
            " — Mozilla Firefox",
            " - Mozilla Firefox",
            " — Floorp",
            " — Waterfox",
            " — LibreWolf",
        ],
        artist_dash_title: false,
    },
    MediaAppProfile {
        id: "brave",
        display_name: "Brave",
        kind: MediaAppKind::Browser,
        exe_stems: &["brave"],
        aumid_tokens: &["brave"],
        idle_titles: &["new tab", "brave"],
        title_suffixes: &[" - Brave"],
        artist_dash_title: false,
    },
    MediaAppProfile {
        id: "opera",
        display_name: "Opera",
        kind: MediaAppKind::Browser,
        exe_stems: &["opera", "opera_gx"],
        aumid_tokens: &["opera"],
        idle_titles: &["speed dial", "opera"],
        title_suffixes: &[" - Opera"],
        artist_dash_title: false,
    },
    MediaAppProfile {
        id: "vivaldi",
        display_name: "Vivaldi",
        kind: MediaAppKind::Browser,
        exe_stems: &["vivaldi"],
        aumid_tokens: &["vivaldi"],
        idle_titles: &["vivaldi"],
        title_suffixes: &[" - Vivaldi"],
        artist_dash_title: false,
    },
    MediaAppProfile {
        id: "arc",
        display_name: "Arc",
        kind: MediaAppKind::Browser,
        exe_stems: &["arc"],
        aumid_tokens: &["thebrowsercompany.arc"],
        idle_titles: &["arc"],
        title_suffixes: &[" - Arc"],
        artist_dash_title: false,
    },
    MediaAppProfile {
        id: "zen",
        display_name: "Zen Browser",
        kind: MediaAppKind::Browser,
        exe_stems: &["zen"],
        aumid_tokens: &["zen-browser", "zenbrowser"],
        idle_titles: &["zen browser"],
        title_suffixes: &[" — Zen Browser", " - Zen Browser"],
        artist_dash_title: false,
    },
    MediaAppProfile {
        id: "yandex",
        display_name: "Yandex Browser",
        kind: MediaAppKind::Browser,
        exe_stems: &["yandex", "browser"],
        aumid_tokens: &["yandex"],
        idle_titles: &["яндекс браузер", "yandex browser"],
        title_suffixes: &[" — Яндекс Браузер", " - Yandex Browser"],
        artist_dash_title: false,
    },
    MediaAppProfile {
        id: "thorium",
        display_name: "Thorium",
        kind: MediaAppKind::Browser,
        exe_stems: &["thorium"],
        aumid_tokens: &["thorium"],
        idle_titles: &["thorium"],
        title_suffixes: &[" - Thorium"],
        artist_dash_title: false,
    },
    // --- Messengers ---
    MediaAppProfile {
        id: "telegram",
        display_name: "Telegram",
        kind: MediaAppKind::Messenger,
        exe_stems: &["telegram", "ayugram", "unigram"],
        aumid_tokens: &["telegram", "ayugram", "unigram"],
        idle_titles: &["telegram", "ayugram", "unigram"],
        title_suffixes: &[],
        artist_dash_title: false,
    },
    MediaAppProfile {
        id: "discord",
        display_name: "Discord",
        kind: MediaAppKind::Messenger,
        exe_stems: &["discord", "vesktop", "armcord"],
        aumid_tokens: &["discord", "vesktop", "armcord"],
        idle_titles: &["discord", "vesktop"],
        title_suffixes: &[" - Discord"],
        artist_dash_title: false,
    },
];

/// Looks up a known media app profile by executable stem (case-insensitive, with or without `.exe`).
pub fn find_media_app_by_exe_stem(stem: &str) -> Option<&'static MediaAppProfile> {
    let clean = stem
        .trim()
        .trim_end_matches(".exe")
        .trim_end_matches(".EXE")
        .to_ascii_lowercase();
    if clean.is_empty() {
        return None;
    }
    KNOWN_MEDIA_APPS
        .iter()
        .find(|p| p.exe_stems.iter().any(|&s| s == clean))
}

/// Looks up a known media app profile by SMTC `SourceAppUserModelId`, exe name, or display name.
pub fn find_media_app_by_source(source_app: &str) -> Option<&'static MediaAppProfile> {
    let clean = source_app.trim();
    if clean.is_empty() {
        return None;
    }
    // 1. Exact stem match first (prevents short tokens from mis-matching exact stems)
    let stem = clean
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(clean)
        .trim_end_matches(".exe")
        .trim_end_matches(".EXE")
        .to_ascii_lowercase();
    if let Some(p) = KNOWN_MEDIA_APPS
        .iter()
        .find(|p| p.exe_stems.iter().any(|&s| s == stem))
    {
        return Some(p);
    }
    // 2. Substring match against ordered AUMID tokens (specific tokens come first in KNOWN_MEDIA_APPS)
    let lower = clean.to_ascii_lowercase();
    KNOWN_MEDIA_APPS
        .iter()
        .find(|p| p.aumid_tokens.iter().any(|&tok| lower.contains(tok)))
}

/// Returns `true` if the executable stem belongs to a supported browser, messenger, or desktop media player.
pub fn is_supported_media_exe_stem(stem: &str) -> bool {
    find_media_app_by_exe_stem(stem).is_some()
}

/// Returns `true` if the executable stem belongs to a dedicated desktop audio or video player.
pub fn is_dedicated_media_player_stem(stem: &str) -> bool {
    find_media_app_by_exe_stem(stem)
        .map(|p| {
            matches!(
                p.kind,
                MediaAppKind::DedicatedAudio | MediaAppKind::DedicatedVideo
            )
        })
        .unwrap_or(false)
}

impl MediaTrackInfo {
    pub fn has_track(&self) -> bool {
        !self.title.trim().is_empty()
    }

    pub fn pretty_source_app(&self) -> String {
        if let Some(profile) = find_media_app_by_source(&self.source_app) {
            return profile.display_name.into();
        }
        if !self.source_app.is_empty() {
            self.source_app
                .trim_end_matches(".exe")
                .trim_end_matches(".EXE")
                .split('!')
                .next()
                .unwrap_or(&self.source_app)
                .to_string()
        } else {
            "Media Player".into()
        }
    }

    /// Formats compact `"Title — Artist"` (or just `"Title"` if artist is empty).
    pub fn display_line(&self, max_chars: usize) -> String {
        let raw = if self.artist.trim().is_empty() {
            self.title.trim().to_string()
        } else {
            format!("{} — {}", self.title.trim(), self.artist.trim())
        };
        if raw.chars().count() <= max_chars {
            raw
        } else {
            let mut s: String = raw.chars().take(max_chars.saturating_sub(1)).collect();
            s.push('…');
            s
        }
    }
}

/// Decodes a WinRT `IRandomAccessStreamReference` thumbnail (PNG/JPG/BMP) into a crisp
/// square premultiplied BGRA8 bitmap via WIC (`size_px` max dimension).
fn decode_smtc_thumbnail(
    thumb_ref: &IRandomAccessStreamReference,
    max_dim: u32,
) -> Option<MediaThumbnail> {
    let stream = thumb_ref.OpenReadAsync().ok()?.get().ok()?;
    let size = stream.Size().ok()? as usize;
    if size == 0 || size > 4 * 1024 * 1024 {
        return None;
    }
    let reader = DataReader::CreateDataReader(&stream).ok()?;
    let loaded = reader.LoadAsync(size as u32).ok()?.get().ok()? as usize;
    if loaded == 0 {
        return None;
    }
    let mut raw_bytes = vec![0u8; loaded];
    reader.ReadBytes(&mut raw_bytes).ok()?;

    unsafe {
        let mem_stream = SHCreateMemStream(Some(&raw_bytes))?;
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let decoder = factory
            .CreateDecoderFromStream(&mem_stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;

        let mut src_w = 0u32;
        let mut src_h = 0u32;
        frame.GetSize(&mut src_w, &mut src_h).ok()?;
        if src_w == 0 || src_h == 0 {
            return None;
        }

        // Preserve aspect ratio while capping max dimension at `max_dim`
        let scale = (max_dim as f32 / src_w.max(src_h) as f32).min(1.0);
        let dst_w = ((src_w as f32 * scale).round() as u32).max(16);
        let dst_h = ((src_h as f32 * scale).round() as u32).max(16);

        let scaler = factory.CreateBitmapScaler().ok()?;
        scaler
            .Initialize(&frame, dst_w, dst_h, WICBitmapInterpolationModeFant)
            .ok()?;

        let converter = factory.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                &scaler,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;

        let stride = dst_w * 4;
        let mut pixels = vec![0u8; (stride * dst_h) as usize];
        converter
            .CopyPixels(std::ptr::null(), stride, &mut pixels)
            .ok()?;
        Some((dst_w, dst_h, pixels))
    }
}

fn resolve_media_fallback_window<'a>(
    source_app: &str,
    windows: &'a [crate::windows_tracker::WindowInfo],
) -> Option<&'a crate::windows_tracker::WindowInfo> {
    let src_l = source_app.to_ascii_lowercase();
    let src_profile = find_media_app_by_source(source_app);
    const MEDIA_HINTS: &[&str] = &[
        "youtube",
        "youtube music",
        "twitch",
        "kick",
        "spotify",
        "soundcloud",
        "deezer",
        "tidal",
        "apple music",
        "яндекс музыка",
        "yandex music",
        "vk music",
        "vk video",
        "вк видео",
        "музыка",
        "bandcamp",
        "mixcloud",
        "netflix",
        "vimeo",
        "rutube",
        "▶",
        "♫",
    ];
    let mut best: Option<(i32, &'a crate::windows_tracker::WindowInfo)> = None;
    for w in windows {
        let stem = Path::new(&w.exe_path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if stem.is_empty() {
            continue;
        }
        let win_profile = find_media_app_by_exe_stem(&stem);
        let exe_matches = src_l.contains(&stem)
            || match (src_profile, win_profile) {
                (Some(sp), Some(wp)) => sp.id == wp.id,
                _ => false,
            };
        if !exe_matches {
            continue;
        }
        let tl = w.title.trim().to_lowercase();
        if tl.is_empty() {
            continue;
        }
        let is_browser = win_profile
            .map(|p| p.kind == MediaAppKind::Browser)
            .unwrap_or(false);
        let mut sc = 10i32;
        if is_browser && MEDIA_HINTS.iter().any(|kw| tl.contains(kw)) {
            sc += 50;
        }
        if w.is_active {
            sc += 15;
        }
        if best.map(|(bs, _)| sc > bs).unwrap_or(true) {
            best = Some((sc, w));
        }
    }
    best.map(|(_, w)| w)
}

/// Parses a fallback window title (e.g. Spotify's `"Artist - Song"` or browser tab title) into
/// `(title, artist)`. Returns `None` for idle/non-playing app titles like `"Spotify Free"`.
pub fn parse_fallback_window_title(source_app: &str, win_title: &str) -> Option<(String, String)> {
    let trimmed = win_title.trim();
    if trimmed.is_empty() {
        return None;
    }
    let tl = trimmed.to_lowercase();
    let profile = find_media_app_by_source(source_app);

    if let Some(p) = profile {
        if p.idle_titles.iter().any(|&idle| tl == idle) {
            return None;
        }
    }

    let mut cleaned = trimmed;
    if let Some(p) = profile {
        for &suffix in p.title_suffixes {
            if let Some(stripped) = cleaned.strip_suffix(suffix) {
                cleaned = stripped.trim();
                break;
            }
        }
        if p.kind == MediaAppKind::Browser {
            for site_suffix in [
                " - YouTube Music",
                " - YouTube",
                " - Twitch",
                " - SoundCloud",
                " - VK Video",
                " - ВКонтакте",
            ] {
                if let Some(stripped) = cleaned.strip_suffix(site_suffix) {
                    if !stripped.trim().is_empty() {
                        cleaned = stripped.trim();
                        break;
                    }
                }
            }
        }
    }

    if cleaned.is_empty() {
        return None;
    }
    let cleaned_l = cleaned.to_lowercase();
    if let Some(p) = profile {
        if p.idle_titles.iter().any(|&idle| cleaned_l == idle) {
            return None;
        }
        if p.artist_dash_title {
            if let Some((artist, title)) = cleaned
                .split_once(" - ")
                .or_else(|| cleaned.split_once(" — "))
            {
                let t = title.trim();
                let a = artist.trim();
                if !t.is_empty() && !a.is_empty() {
                    return Some((t.to_string(), a.to_string()));
                }
            }
        }
    }

    Some((cleaned.to_string(), String::new()))
}

/// Checks whether an SMTC `SourceAppUserModelId` (`session_id`) matches a requested `target`
/// identifier (including Store package AUMIDs such as `SpotifyAB.SpotifyMusic_...!Spotify`
/// matching `"Spotify.exe"` or `AppleInc.AppleMusicWin_...` matching `"AppleMusic.exe"`).
pub fn media_source_matches(session_id: &str, target: &str) -> bool {
    if session_id.eq_ignore_ascii_case(target) {
        return true;
    }
    match (
        find_media_app_by_source(session_id),
        find_media_app_by_source(target),
    ) {
        (Some(a), Some(b)) => a.id == b.id,
        _ => false,
    }
}

/// Priority rank for sorting/selecting SMTC media sessions (lower = higher priority).
/// Actively playing sessions always beat paused/idle sessions even when Windows marks a paused
/// player as `GetCurrentSession()`.
pub fn rank_media_session_priority(is_playing: bool, is_current: bool) -> u8 {
    match (is_playing, is_current) {
        (true, true) => 0,
        (true, false) => 1,
        (false, true) => 2,
        (false, false) => 3,
    }
}

fn map_winrt_repeat_mode(mode: MediaPlaybackAutoRepeatMode) -> MediaRepeatMode {
    if mode == MediaPlaybackAutoRepeatMode::Track {
        MediaRepeatMode::Track
    } else if mode == MediaPlaybackAutoRepeatMode::List {
        MediaRepeatMode::List
    } else {
        MediaRepeatMode::None
    }
}

fn run_media_mta<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    if let Ok(guard) = ComApartmentGuard::init_mta() {
        let res = f();
        drop(guard);
        return Some(res);
    }
    thread::Builder::new()
        .name("glass-media-mta".into())
        .spawn(move || {
            let Ok(guard) = ComApartmentGuard::init_mta() else {
                return None;
            };
            let res = f();
            drop(guard);
            Some(res)
        })
        .ok()?
        .join()
        .ok()
        .flatten()
}

fn extract_session_info(
    session: &GlobalSystemMediaTransportControlsSession,
    include_thumbnail: bool,
) -> Option<MediaSessionItem> {
    let playback = session.GetPlaybackInfo().ok()?;
    let status = playback.PlaybackStatus().ok()?;
    if status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Closed {
        return None;
    }
    let is_playing = status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
    let controls = playback.Controls().ok();
    let shuffle_supported = controls
        .as_ref()
        .and_then(|c| c.IsShuffleEnabled().ok())
        .unwrap_or(false);
    let repeat_supported = controls
        .as_ref()
        .and_then(|c| c.IsRepeatEnabled().ok())
        .unwrap_or(false);
    let is_shuffle = playback
        .IsShuffleActive()
        .ok()
        .and_then(|r| r.Value().ok())
        .unwrap_or(false);
    let repeat_mode = playback
        .AutoRepeatMode()
        .ok()
        .and_then(|r| r.Value().ok())
        .map(map_winrt_repeat_mode)
        .unwrap_or(MediaRepeatMode::None);

    let props = session
        .TryGetMediaPropertiesAsync()
        .ok()
        .and_then(|op| op.get().ok());
    let mut title = props
        .as_ref()
        .and_then(|p| p.Title().ok())
        .map(|s| s.to_string())
        .unwrap_or_default();
    let mut artist = props
        .as_ref()
        .and_then(|p| p.Artist().ok())
        .map(|s| s.to_string())
        .unwrap_or_default();
    let album = props
        .as_ref()
        .and_then(|p| p.AlbumTitle().ok())
        .map(|s| s.to_string())
        .unwrap_or_default();
    let source_app = session
        .SourceAppUserModelId()
        .ok()
        .map(|s| s.to_string())
        .unwrap_or_default();

    if props.is_none() && !is_playing {
        return None;
    }

    if title.trim().is_empty() {
        if !album.trim().is_empty() {
            title = album.clone();
        } else if !artist.trim().is_empty() {
            title = artist.clone();
        } else if is_playing {
            let wins = enumerate_app_windows();
            if let Some(w) = resolve_media_fallback_window(&source_app, &wins) {
                if let Some((parsed_t, parsed_a)) =
                    parse_fallback_window_title(&source_app, &w.title)
                {
                    title = parsed_t;
                    if artist.trim().is_empty() {
                        artist = parsed_a;
                    }
                } else {
                    title = w.title.trim().to_string();
                }
            } else {
                let fallback_app = MediaTrackInfo {
                    source_app: source_app.clone(),
                    ..Default::default()
                }
                .pretty_source_app();
                if !fallback_app.is_empty() {
                    title = fallback_app;
                }
            }
        }
    }
    if title.trim().is_empty() {
        return None;
    }

    let (position_secs, duration_secs) = session
        .GetTimelineProperties()
        .ok()
        .map(|tl| {
            let mut pos_100ns = tl.Position().map(|t| t.Duration).unwrap_or(0).max(0);
            let end_100ns = tl.EndTime().map(|t| t.Duration).unwrap_or(0).max(0);
            // Windows SMTC often freezes `Position()` between seeks/pauses and exposes `LastUpdatedTime`
            // (Windows FILETIME 100ns ticks). Extrapolate live elapsed time when actively playing!
            if is_playing && end_100ns > 0 {
                if let Ok(last_upd) = tl.LastUpdatedTime() {
                    if last_upd.UniversalTime > 0 {
                        let ft: FILETIME = unsafe { GetSystemTimeAsFileTime() };
                        let now_100ns =
                            ((ft.dwHighDateTime as i64) << 32) | (ft.dwLowDateTime as u32 as i64);
                        let delta = now_100ns.saturating_sub(last_upd.UniversalTime);
                        if delta > 0 && delta < 12 * 3600 * 10_000_000 {
                            pos_100ns = pos_100ns.saturating_add(delta).min(end_100ns);
                        }
                    }
                }
            }
            (
                (pos_100ns / 10_000_000).clamp(0, u32::MAX as i64) as u32,
                (end_100ns / 10_000_000).clamp(0, u32::MAX as i64) as u32,
            )
        })
        .unwrap_or((0, 0));

    let thumbnail = if include_thumbnail {
        let max_px = MEDIA_ARTWORK_MAX_PX.load(Ordering::Relaxed);
        props
            .as_ref()
            .and_then(|p| p.Thumbnail().ok())
            .and_then(|tref| decode_smtc_thumbnail(&tref, max_px))
    } else {
        None
    };

    Some(MediaSessionItem {
        info: MediaTrackInfo {
            title: title.trim().to_string(),
            artist: artist.trim().to_string(),
            album: album.trim().to_string(),
            is_playing,
            source_app,
            position_secs,
            duration_secs,
            shuffle_supported,
            is_shuffle,
            repeat_supported,
            repeat_mode,
        },
        thumbnail,
    })
}

/// Fallback: discovers actively playing unmuted WASAPI audio streams (e.g. Spotify with
/// desktop overlay / SMTC disabled, or browser streams whose SMTC session is suppressed).
fn query_wasapi_media_fallback(existing_sources: &[String]) -> Vec<MediaSessionItem> {
    let mut out = Vec::new();
    let audio_sessions = crate::audio_mixer::list_app_audio_sessions();
    let mut open_wins_cache: Option<Vec<crate::windows_tracker::WindowInfo>> = None;
    for sess in audio_sessions {
        if sess.is_system_sounds || !sess.is_active || sess.muted {
            continue;
        }
        let stem = Path::new(&sess.exe_path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !is_supported_media_exe_stem(&stem) {
            continue;
        }
        let dedicated = is_dedicated_media_player_stem(&stem);
        if !dedicated && sess.peak <= 0.001 {
            continue;
        }
        let already = existing_sources.iter().any(|src| {
            crate::audio_mixer::find_audio_session_for_media_source(
                src,
                std::slice::from_ref(&sess),
            )
            .is_some()
        });
        if already {
            continue;
        }
        let wins = open_wins_cache.get_or_insert_with(enumerate_app_windows);
        if let Some(w) = resolve_media_fallback_window(&stem, wins) {
            let Some((title, artist)) = parse_fallback_window_title(&stem, &w.title) else {
                continue;
            };
            let exe_file = Path::new(&sess.exe_path)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(&stem)
                .to_string();
            out.push(MediaSessionItem {
                info: MediaTrackInfo {
                    title,
                    artist,
                    album: String::new(),
                    is_playing: true,
                    source_app: exe_file,
                    position_secs: 0,
                    duration_secs: 0,
                    ..Default::default()
                },
                thumbnail: None,
            });
        }
    }
    out
}

fn query_smtc_current(
    manager: &GlobalSystemMediaTransportControlsSessionManager,
) -> Option<MediaTrackInfo> {
    let cur_sess = manager.GetCurrentSession().ok();
    let cur_source = cur_sess
        .as_ref()
        .and_then(|s| s.SourceAppUserModelId().ok())
        .map(|s| s.to_string())
        .unwrap_or_default();

    let mut best: Option<(u8, MediaTrackInfo)> = None;
    let mut smtc_sources: Vec<String> = Vec::new();
    if let Ok(sessions) = manager.GetSessions() {
        let count = sessions.Size().unwrap_or(0).min(24);
        for i in 0..count {
            if let Ok(sess) = sessions.GetAt(i) {
                if let Some(item) = extract_session_info(&sess, false) {
                    smtc_sources.push(item.info.source_app.clone());
                    let is_cur = !cur_source.is_empty()
                        && item.info.source_app.eq_ignore_ascii_case(&cur_source);
                    let rank = rank_media_session_priority(item.info.is_playing, is_cur);
                    if best.as_ref().map(|(r, _)| rank < *r).unwrap_or(true) {
                        best = Some((rank, item.info));
                    }
                }
            }
        }
    }
    if let Some(cs) = cur_sess {
        if let Some(item) = extract_session_info(&cs, false) {
            smtc_sources.push(item.info.source_app.clone());
            let rank = rank_media_session_priority(item.info.is_playing, true);
            if best.as_ref().map(|(r, _)| rank < *r).unwrap_or(true) {
                best = Some((rank, item.info));
            }
        }
    }
    // If no SMTC session is actively playing, check WASAPI active audio fallback (e.g. Spotify with SMTC off)
    let has_playing_smtc = best.as_ref().map(|(_, i)| i.is_playing).unwrap_or(false);
    if !has_playing_smtc {
        if let Some(fb) = query_wasapi_media_fallback(&smtc_sources)
            .into_iter()
            .next()
        {
            return Some(fb.info);
        }
    }
    best.map(|(_, info)| info)
}

/// On-demand query returning ALL active SMTC media sessions with decoded artwork thumbnails
/// (plus any unrepresented active audio browser/player sessions), sorted with actively playing
/// streams first so YouTube/Edge and Spotify are both always visible and switchable.
pub fn query_all_media_sessions_with_artwork() -> Vec<MediaSessionItem> {
    run_media_mta(|| {
        let mut out: Vec<MediaSessionItem> = Vec::new();
        let mut cur_source = String::new();
        if let Some(mgr) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
            .ok()
            .and_then(|op| op.get().ok())
        {
            let cur_sess = mgr.GetCurrentSession().ok();
            cur_source = cur_sess
                .as_ref()
                .and_then(|s| s.SourceAppUserModelId().ok())
                .map(|s| s.to_string())
                .unwrap_or_default();

            if let Ok(sessions) = mgr.GetSessions() {
                let count = sessions.Size().unwrap_or(0).min(24);
                for i in 0..count {
                    if let Ok(sess) = sessions.GetAt(i) {
                        if let Some(item) = extract_session_info(&sess, true) {
                            out.push(item);
                        }
                    }
                }
            }
            if let Some(cs) = cur_sess {
                if let Some(item) = extract_session_info(&cs, true) {
                    let dup = out.iter().any(|existing| {
                        existing
                            .info
                            .source_app
                            .eq_ignore_ascii_case(&item.info.source_app)
                            && existing.info.title == item.info.title
                    });
                    if !dup {
                        out.push(item);
                    }
                }
            }
        }

        let existing_sources: Vec<String> = out.iter().map(|i| i.info.source_app.clone()).collect();
        out.extend(query_wasapi_media_fallback(&existing_sources));

        out.sort_by(|a, b| {
            let a_cur =
                !cur_source.is_empty() && a.info.source_app.eq_ignore_ascii_case(&cur_source);
            let b_cur =
                !cur_source.is_empty() && b.info.source_app.eq_ignore_ascii_case(&cur_source);
            rank_media_session_priority(a.info.is_playing, a_cur)
                .cmp(&rank_media_session_priority(b.info.is_playing, b_cur))
        });
        out.truncate(MEDIA_MAX_SESSIONS.load(Ordering::Relaxed));

        out
    })
    .unwrap_or_default()
}

/// Fast query returning only the primary/active SMTC session with decoded artwork thumbnail
/// (used by Sound Flyout, Media Banner & Widgets for instant load).
pub fn query_primary_media_with_artwork() -> Option<MediaSessionItem> {
    run_media_mta(|| {
        let mut best: Option<(u8, GlobalSystemMediaTransportControlsSession)> = None;
        let mut smtc_sources: Vec<String> = Vec::new();
        if let Some(mgr) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
            .ok()
            .and_then(|op| op.get().ok())
        {
            let cur_sess = mgr.GetCurrentSession().ok();
            let cur_source = cur_sess
                .as_ref()
                .and_then(|s| s.SourceAppUserModelId().ok())
                .map(|s| s.to_string())
                .unwrap_or_default();

            if let Ok(sessions) = mgr.GetSessions() {
                let count = sessions.Size().unwrap_or(0).min(24);
                for i in 0..count {
                    if let Ok(sess) = sessions.GetAt(i) {
                        if let Some(item) = extract_session_info(&sess, false) {
                            smtc_sources.push(item.info.source_app.clone());
                            let is_cur = !cur_source.is_empty()
                                && item.info.source_app.eq_ignore_ascii_case(&cur_source);
                            let rank = rank_media_session_priority(item.info.is_playing, is_cur);
                            if best.as_ref().map(|(r, _)| rank < *r).unwrap_or(true) {
                                best = Some((rank, sess));
                            }
                        }
                    }
                }
            }
            if let Some(cs) = cur_sess {
                if let Some(item) = extract_session_info(&cs, false) {
                    smtc_sources.push(item.info.source_app.clone());
                    let rank = rank_media_session_priority(item.info.is_playing, true);
                    if best.as_ref().map(|(r, _)| rank < *r).unwrap_or(true) {
                        best = Some((rank, cs));
                    }
                }
            }
        }
        let has_playing_smtc = best.as_ref().map(|(r, _)| *r <= 1).unwrap_or(false);
        if !has_playing_smtc {
            if let Some(fb) = query_wasapi_media_fallback(&smtc_sources)
                .into_iter()
                .next()
            {
                return Some(fb);
            }
        }
        best.and_then(|(_, sess)| extract_session_info(&sess, true))
    })
    .flatten()
}

static MEDIA_SEEK_WORKER: OnceLock<glass_core::LatestValueWorker<(String, u32)>> = OnceLock::new();
static MEDIA_CMD_TX: OnceLock<Mutex<Sender<(String, MediaControlCmd)>>> = OnceLock::new();

fn execute_seek_with_manager(
    mgr: &GlobalSystemMediaTransportControlsSessionManager,
    target: &str,
    position_secs: u32,
) -> bool {
    let ticks_100ns = (position_secs as i64) * 10_000_000;
    let mut chosen = None;
    if !target.is_empty() {
        if let Ok(sessions) = mgr.GetSessions() {
            let count = sessions.Size().unwrap_or(0).min(24);
            for i in 0..count {
                if let Ok(sess) = sessions.GetAt(i) {
                    let sid = sess
                        .SourceAppUserModelId()
                        .ok()
                        .map(|s| s.to_string())
                        .unwrap_or_default();
                    if media_source_matches(&sid, target) {
                        chosen = Some(sess);
                        break;
                    }
                }
            }
        }
    }
    if chosen.is_none() {
        chosen = mgr.GetCurrentSession().ok();
    }
    if let Some(sess) = chosen {
        if let Ok(op) = sess.TryChangePlaybackPositionAsync(ticks_100ns) {
            return op.get().is_ok();
        }
    }
    false
}

/// Seeks a specific SMTC media session to `position_secs` via a single coalescing
/// latest-value background worker (zero per-drag OS thread spawns).
pub fn seek_media_session(source_app: &str, position_secs: u32) {
    struct SeekThreadState {
        // Declared BEFORE `com_guard` so the WinRT COM proxy drops strictly before `CoUninitialize`.
        cached_mgr: Option<GlobalSystemMediaTransportControlsSessionManager>,
        com_guard: Option<ComApartmentGuard>,
        com_inited: bool,
    }
    thread_local! {
        static SEEK_STATE: std::cell::RefCell<SeekThreadState> = const {
            std::cell::RefCell::new(SeekThreadState {
                cached_mgr: None,
                com_guard: None,
                com_inited: false,
            })
        };
    }

    let worker = MEDIA_SEEK_WORKER.get_or_init(|| {
        glass_core::LatestValueWorker::spawn(
            "glass-media-seek",
            move |(target, pos): (String, u32)| {
                SEEK_STATE.with(|cell| {
                    let Ok(mut st) = cell.try_borrow_mut() else {
                        return;
                    };
                    if !st.com_inited {
                        st.com_inited = true;
                        st.com_guard = ComApartmentGuard::init_mta().ok();
                    }
                    if st.com_guard.is_none() {
                        return;
                    }
                    if st.cached_mgr.is_none() {
                        st.cached_mgr =
                            GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                                .ok()
                                .and_then(|op| op.get().ok());
                    }
                    if let Some(ref mgr) = st.cached_mgr {
                        if !execute_seek_with_manager(mgr, &target, pos) {
                            // Refresh manager once on failure (e.g., media service restart).
                            st.cached_mgr =
                                GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                                    .ok()
                                    .and_then(|op| op.get().ok());
                            if let Some(ref fresh_mgr) = st.cached_mgr {
                                let _ = execute_seek_with_manager(fresh_mgr, &target, pos);
                            }
                        }
                    }
                });
            },
        )
    });
    worker.submit((source_app.to_string(), position_secs));
}

/// Sends a media transport command (`TogglePlayPause`, `Next`, `Previous`, `ToggleShuffle`, `CycleRepeat`)
/// directly to a specific SMTC session by `source_app`, falling back to global media keys if not found.
pub fn control_media_session(source_app: &str, cmd: MediaControlCmd) {
    let target = source_app.to_string();
    let handled = run_media_mta(move || {
        let mut ok = false;
        if let Some(mgr) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
            .ok()
            .and_then(|op| op.get().ok())
        {
            let mut chosen = None;
            if !target.is_empty() {
                if let Ok(sessions) = mgr.GetSessions() {
                    let count = sessions.Size().unwrap_or(0).min(24);
                    for i in 0..count {
                        if let Ok(sess) = sessions.GetAt(i) {
                            let sid = sess
                                .SourceAppUserModelId()
                                .ok()
                                .map(|s| s.to_string())
                                .unwrap_or_default();
                            if media_source_matches(&sid, &target) {
                                chosen = Some(sess);
                                break;
                            }
                        }
                    }
                }
            }
            if chosen.is_none() {
                chosen = mgr.GetCurrentSession().ok();
            }
            if let Some(sess) = chosen {
                ok = match cmd {
                    MediaControlCmd::TogglePlayPause => sess
                        .TryTogglePlayPauseAsync()
                        .ok()
                        .and_then(|op| op.get().ok())
                        .unwrap_or(false),
                    MediaControlCmd::Next => sess
                        .TrySkipNextAsync()
                        .ok()
                        .and_then(|op| op.get().ok())
                        .unwrap_or(false),
                    MediaControlCmd::Previous => sess
                        .TrySkipPreviousAsync()
                        .ok()
                        .and_then(|op| op.get().ok())
                        .unwrap_or(false),
                    MediaControlCmd::ToggleShuffle => {
                        let cur = sess
                            .GetPlaybackInfo()
                            .ok()
                            .and_then(|p| p.IsShuffleActive().ok())
                            .and_then(|r| r.Value().ok())
                            .unwrap_or(false);
                        sess.TryChangeShuffleActiveAsync(!cur)
                            .ok()
                            .and_then(|op| op.get().ok())
                            .unwrap_or(false)
                    }
                    MediaControlCmd::CycleRepeat => {
                        let cur = sess
                            .GetPlaybackInfo()
                            .ok()
                            .and_then(|p| p.AutoRepeatMode().ok())
                            .and_then(|r| r.Value().ok())
                            .map(map_winrt_repeat_mode)
                            .unwrap_or(MediaRepeatMode::None);
                        let next = match cur {
                            MediaRepeatMode::None => MediaPlaybackAutoRepeatMode::List,
                            MediaRepeatMode::List => MediaPlaybackAutoRepeatMode::Track,
                            MediaRepeatMode::Track => MediaPlaybackAutoRepeatMode::None,
                        };
                        sess.TryChangeAutoRepeatModeAsync(next)
                            .ok()
                            .and_then(|op| op.get().ok())
                            .unwrap_or(false)
                    }
                };
            }
        }
        ok
    })
    .unwrap_or(false);

    if !handled {
        match cmd {
            MediaControlCmd::TogglePlayPause => media_play_pause(),
            MediaControlCmd::Next => media_next(),
            MediaControlCmd::Previous => media_prev(),
            MediaControlCmd::ToggleShuffle | MediaControlCmd::CycleRepeat => {}
        }
    }
}

/// Non-blocking fire-and-forget media transport command dispatched on a single persistent worker.
pub fn control_media_session_async(source_app: &str, cmd: MediaControlCmd) {
    let tx_lock = MEDIA_CMD_TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<(String, MediaControlCmd)>();
        let _ = thread::Builder::new()
            .name("glass-media-cmd".into())
            .spawn(move || {
                let _com = ComApartmentGuard::init_mta().ok();
                while let Ok((target, c)) = rx.recv() {
                    control_media_session(&target, c);
                }
            });
        Mutex::new(tx)
    });
    if let Ok(tx) = tx_lock.lock() {
        let _ = tx.send((source_app.to_string(), cmd));
    }
}

/// Computes match score between an SMTC `(source_app, track_title)` and a candidate window `(exe_path, title)`.
pub fn score_media_window_match(
    source_app: &str,
    track_title: &str,
    win_exe_path: &str,
    win_title: &str,
) -> i32 {
    let src_l = source_app.to_ascii_lowercase();
    let stem = Path::new(win_exe_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let wt_l = win_title.to_lowercase();
    let tt_l = track_title.trim().to_lowercase();

    let mut score = 0i32;

    // 1. Direct executable stem or unified KNOWN_MEDIA_APPS profile match
    let exe_match = if !stem.is_empty() && !src_l.is_empty() {
        src_l.contains(&stem)
            || match (
                find_media_app_by_source(source_app),
                find_media_app_by_exe_stem(&stem),
            ) {
                (Some(sp), Some(wp)) => sp.id == wp.id,
                _ => false,
            }
    } else {
        false
    };
    if exe_match {
        score += 50;
    }

    // 2. Exact or partial track title inside window title (distinguishes the exact browser window playing the stream!)
    if !tt_l.is_empty() && !wt_l.is_empty() {
        if wt_l.contains(&tt_l) {
            score += 120;
        } else {
            // Check prefix/word overlap (e.g. "inkmate666 Live Stream" inside "inkmate666 Live Stream - YouTube - Microsoft Edge")
            let prefix: String = tt_l.chars().take(18).collect();
            if prefix.len() >= 4 && wt_l.contains(&prefix) {
                score += 90;
            } else {
                let mut matched_words = 0i32;
                for word in tt_l
                    .split_whitespace()
                    .filter(|w| w.chars().count() >= 3)
                    .take(6)
                {
                    if wt_l.contains(word) {
                        matched_words += 1;
                    }
                }
                score += matched_words * 22;
            }
        }
    }

    score
}

/// Switches focus directly to the exact window playing the given SMTC media session
/// (including restoring it if minimized OR hidden in GlassShell's TopBar Tray shelf!).
pub fn focus_media_source_window(source_app: &str, track_title: &str) -> bool {
    // 1. Check live desktop/minimized windows
    let live = enumerate_app_windows();
    let mut best_live: Option<(i32, isize)> = None;
    for w in &live {
        let sc = score_media_window_match(source_app, track_title, &w.exe_path, &w.title);
        if sc >= 40 && best_live.map(|(b, _)| sc > b).unwrap_or(true) {
            best_live = Some((sc, w.hwnd));
        }
    }

    // 2. Also check windows tucked into GlassShell's TopBar Hidden Shelf!
    let hidden = list_hidden_tray_windows();
    let mut best_hidden: Option<(i32, isize)> = None;
    for h in &hidden {
        let sc = score_media_window_match(source_app, track_title, &h.exe_path, &h.title);
        if sc >= 40 && best_hidden.map(|(b, _)| sc > b).unwrap_or(true) {
            best_hidden = Some((sc, h.hwnd));
        }
    }

    if let (Some((hs, hh)), Some((ls, _))) = (best_hidden, best_live) {
        if hs > ls {
            return restore_window_from_tray(hh);
        }
    } else if let (Some((_, hh)), None) = (best_hidden, best_live) {
        return restore_window_from_tray(hh);
    }

    if let Some((_, hwnd_val)) = best_live {
        unsafe {
            let h = HWND(hwnd_val as *mut _);
            if IsIconic(h).as_bool() {
                let _ = ShowWindow(h, SW_RESTORE);
            }
            let _ = SetForegroundWindow(h);
        }
        return true;
    }

    false
}

/// Returns `true` when track metadata or playback state changed (ignoring live `position_secs` ticks
/// so TopBar does not redraw every second while a track is playing).
pub fn track_metadata_changed(
    prev: &Option<MediaTrackInfo>,
    next: &Option<MediaTrackInfo>,
) -> bool {
    match (prev, next) {
        (None, None) => false,
        (Some(a), Some(b)) => {
            a.title != b.title
                || a.artist != b.artist
                || a.album != b.album
                || a.is_playing != b.is_playing
                || a.source_app != b.source_app
                || a.duration_secs != b.duration_secs
                || a.shuffle_supported != b.shuffle_supported
                || a.is_shuffle != b.is_shuffle
                || a.repeat_supported != b.repeat_supported
                || a.repeat_mode != b.repeat_mode
        }
        _ => true,
    }
}

struct MediaWakeState {
    stopped: bool,
    dirty: bool,
    sessions_dirty: bool,
}

fn signal_media_wake(pair: &Arc<(Mutex<MediaWakeState>, Condvar)>) {
    if let Ok(mut st) = pair.0.lock() {
        st.dirty = true;
        pair.1.notify_one();
    }
}

fn signal_media_sessions_changed(pair: &Arc<(Mutex<MediaWakeState>, Condvar)>) {
    if let Ok(mut st) = pair.0.lock() {
        st.dirty = true;
        st.sessions_dirty = true;
        pair.1.notify_one();
    }
}

#[implement(IAudioSessionNotification)]
struct AudioSessionWakeNotifier {
    wake: Arc<(Mutex<MediaWakeState>, Condvar)>,
}

impl IAudioSessionNotification_Impl for AudioSessionWakeNotifier_Impl {
    fn OnSessionCreated(
        &self,
        _newsession: Option<&IAudioSessionControl>,
    ) -> windows::core::Result<()> {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            signal_media_wake(&self.wake);
        }));
        Ok(())
    }
}

struct TrackedSessionSub {
    _source_id: String,
    session: GlobalSystemMediaTransportControlsSession,
    props_token: Option<EventRegistrationToken>,
    playback_token: Option<EventRegistrationToken>,
}

impl TrackedSessionSub {
    fn unsubscribe(self) {
        if let Some(tok) = self.props_token {
            let _ = self.session.RemoveMediaPropertiesChanged(tok);
        }
        if let Some(tok) = self.playback_token {
            let _ = self.session.RemovePlaybackInfoChanged(tok);
        }
    }
}

fn subscribe_session_events(
    session: GlobalSystemMediaTransportControlsSession,
    source_id: String,
    wake_pair: &Arc<(Mutex<MediaWakeState>, Condvar)>,
) -> TrackedSessionSub {
    let w1 = Arc::clone(wake_pair);
    let props_token = session
        .MediaPropertiesChanged(&TypedEventHandler::<
            GlobalSystemMediaTransportControlsSession,
            MediaPropertiesChangedEventArgs,
        >::new(move |_, _| {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                signal_media_wake(&w1);
            }));
            Ok(())
        }))
        .ok();
    let w2 = Arc::clone(wake_pair);
    let playback_token = session
        .PlaybackInfoChanged(&TypedEventHandler::<
            GlobalSystemMediaTransportControlsSession,
            PlaybackInfoChangedEventArgs,
        >::new(move |_, _| {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                signal_media_wake(&w2);
            }));
            Ok(())
        }))
        .ok();
    TrackedSessionSub {
        _source_id: source_id,
        session,
        props_token,
        playback_token,
    }
}

/// Event-driven background worker monitoring Windows System Media Transport Controls (SMTC)
/// across ALL active/idle sessions plus Core Audio session notifications.
/// Uses WinRT `CurrentSessionChanged` / `SessionsChanged` / `MediaPropertiesChanged` /
/// `PlaybackInfoChanged` push events so idle & playing CPU usage is 0% (zero 900ms polling).
pub struct MediaSessionService {
    current: Arc<Mutex<Option<MediaTrackInfo>>>,
    wake_pair: Arc<(Mutex<MediaWakeState>, Condvar)>,
    handle: Option<thread::JoinHandle<()>>,
}

impl MediaSessionService {
    pub fn start(notify_hwnd: isize, notify_msg: u32) -> Self {
        let current = Arc::new(Mutex::new(None));
        let wake_pair = Arc::new((
            Mutex::new(MediaWakeState {
                stopped: false,
                dirty: true,
                sessions_dirty: true,
            }),
            Condvar::new(),
        ));
        let cur_bg = Arc::clone(&current);
        let wake_bg = Arc::clone(&wake_pair);

        let handle = thread::Builder::new()
            .name("glass-smtc-monitor".into())
            .spawn(move || {
                let Ok(_com) = ComApartmentGuard::init_mta() else {
                    return;
                };
                {
                    // Optional Core Audio session creation push notifier (wakes worker when
                    // players like Spotify open an audio stream even if SMTC is disabled).
                    let audio_sub: Option<(IAudioSessionManager2, IAudioSessionNotification)> =
                        unsafe {
                            let enumerator: Option<IMMDeviceEnumerator> =
                                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok();
                            enumerator
                                .and_then(|e| e.GetDefaultAudioEndpoint(eRender, eMultimedia).ok())
                                .and_then(|d| d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None).ok())
                                .and_then(|mgr| {
                                    let notifier: IAudioSessionNotification =
                                        AudioSessionWakeNotifier {
                                            wake: Arc::clone(&wake_bg),
                                        }
                                        .into();
                                    mgr.RegisterSessionNotification(&notifier)
                                        .ok()
                                        .map(|_| (mgr, notifier))
                                })
                        };

                    let manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                        .ok()
                        .and_then(|op| op.get().ok());

                    if let Some(mgr) = manager {
                        let w_cur = Arc::clone(&wake_bg);
                        let cur_tok = mgr
                            .CurrentSessionChanged(&TypedEventHandler::<
                                GlobalSystemMediaTransportControlsSessionManager,
                                CurrentSessionChangedEventArgs,
                            >::new(
                                move |_, _| {
                                    let _ = std::panic::catch_unwind(
                                        std::panic::AssertUnwindSafe(|| {
                                            signal_media_sessions_changed(&w_cur);
                                        }),
                                    );
                                    Ok(())
                                },
                            ))
                            .ok();
                        let w_sess = Arc::clone(&wake_bg);
                        let sess_tok = mgr
                            .SessionsChanged(&TypedEventHandler::<
                                GlobalSystemMediaTransportControlsSessionManager,
                                SessionsChangedEventArgs,
                            >::new(move |_, _| {
                                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                                    || {
                                        signal_media_sessions_changed(&w_sess);
                                    },
                                ));
                                Ok(())
                            }))
                            .ok();
                        let mgr_events_ok = cur_tok.is_some() && sess_tok.is_some();

                        let mut tracked: Vec<TrackedSessionSub> = Vec::new();
                        let mut last: Option<MediaTrackInfo> = None;

                        loop {
                            let need_resub = {
                                let Ok(mut st) = wake_bg.0.lock() else {
                                    break;
                                };
                                if st.stopped {
                                    break;
                                }
                                st.dirty = false;
                                let sd = st.sessions_dirty;
                                st.sessions_dirty = false;
                                sd
                            };

                            // Subscribe to ALL SMTC sessions (even paused/empty-title ones like
                            // freshly launched Spotify) so PlaybackInfoChanged / MediaPropertiesChanged
                            // always wake us immediately with 0% idle CPU.
                            if need_resub {
                                for old in tracked.drain(..) {
                                    old.unsubscribe();
                                }
                                let mut seen_ids: Vec<String> = Vec::new();
                                if let Ok(sessions) = mgr.GetSessions() {
                                    let count = sessions.Size().unwrap_or(0).min(24);
                                    for i in 0..count {
                                        if let Ok(s) = sessions.GetAt(i) {
                                            let sid = s
                                                .SourceAppUserModelId()
                                                .ok()
                                                .map(|v| v.to_string())
                                                .unwrap_or_default();
                                            seen_ids.push(sid.clone());
                                            tracked.push(subscribe_session_events(
                                                s, sid, &wake_bg,
                                            ));
                                        }
                                    }
                                }
                                if let Ok(cs) = mgr.GetCurrentSession() {
                                    let sid = cs
                                        .SourceAppUserModelId()
                                        .ok()
                                        .map(|v| v.to_string())
                                        .unwrap_or_default();
                                    let already = !sid.is_empty()
                                        && seen_ids.iter().any(|x| x.eq_ignore_ascii_case(&sid));
                                    if !already {
                                        tracked.push(subscribe_session_events(cs, sid, &wake_bg));
                                    }
                                }
                            }

                            let next = query_smtc_current(&mgr);

                            if track_metadata_changed(&last, &next) {
                                let track_changed = match (&last, &next) {
                                    (Some(a), Some(b)) => {
                                        a.title != b.title || a.artist != b.artist
                                    }
                                    (None, Some(_)) => true,
                                    _ => false,
                                };
                                last = next.clone();
                                if let Ok(mut guard) = cur_bg.lock() {
                                    *guard = next;
                                }
                                if notify_hwnd != 0 {
                                    unsafe {
                                        let _ = PostMessageW(
                                            HWND(notify_hwnd as *mut _),
                                            notify_msg,
                                            WPARAM(if track_changed { 1 } else { 0 }),
                                            LPARAM(0),
                                        );
                                    }
                                }
                            }

                            let session_events_ok = tracked
                                .iter()
                                .all(|s| s.props_token.is_some() && s.playback_token.is_some());
                            let fully_event_driven = mgr_events_ok && session_events_ok;

                            let Ok(guard) = wake_bg.0.lock() else {
                                break;
                            };
                            if guard.stopped {
                                break;
                            }
                            if guard.dirty {
                                continue;
                            }
                            if fully_event_driven {
                                drop(wake_bg.1.wait_while(guard, |st| !st.stopped && !st.dirty));
                            } else {
                                drop(wake_bg.1.wait_timeout_while(
                                    guard,
                                    Duration::from_millis(3000),
                                    |st| !st.stopped && !st.dirty,
                                ));
                            }
                        }

                        for old in tracked.drain(..) {
                            old.unsubscribe();
                        }
                        if let Some(tok) = cur_tok {
                            let _ = mgr.RemoveCurrentSessionChanged(tok);
                        }
                        if let Some(tok) = sess_tok {
                            let _ = mgr.RemoveSessionsChanged(tok);
                        }
                    }

                    if let Some((audio_mgr, notifier)) = audio_sub {
                        unsafe {
                            let _ = audio_mgr.UnregisterSessionNotification(&notifier);
                        }
                    }
                }
            })
            .ok();

        Self {
            current,
            wake_pair,
            handle,
        }
    }

    pub fn current(&self) -> Option<MediaTrackInfo> {
        self.current.lock().ok().and_then(|g| g.clone())
    }

    /// Wakes the background monitor immediately (e.g., when a known media player window becomes
    /// foreground or changes its title) with zero polling overhead.
    pub fn poke(&self) {
        signal_media_wake(&self.wake_pair);
    }
}

impl Drop for MediaSessionService {
    fn drop(&mut self) {
        if let Ok(mut g) = self.wake_pair.0.lock() {
            g.stopped = true;
            self.wake_pair.1.notify_all();
        }
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_track_display_line_with_truncation() {
        let t = MediaTrackInfo {
            title: "Nightcall".into(),
            artist: "Kavinsky".into(),
            album: "OutRun".into(),
            is_playing: true,
            source_app: "Spotify".into(),
            position_secs: 65,
            duration_secs: 258,
            ..Default::default()
        };
        assert_eq!(t.display_line(40), "Nightcall — Kavinsky");
        assert_eq!(t.display_line(10), "Nightcall…");

        let no_artist = MediaTrackInfo {
            title: "Podcast Ep 1".into(),
            artist: String::new(),
            album: String::new(),
            is_playing: false,
            source_app: String::new(),
            position_secs: 0,
            duration_secs: 0,
            ..Default::default()
        };
        assert_eq!(no_artist.display_line(30), "Podcast Ep 1");
    }

    #[test]
    fn media_window_matcher_picks_exact_browser_tab_window() {
        let s_exact = score_media_window_match(
            "MSEdge",
            "inkmate666 Live Stream - YouTube",
            r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
            "inkmate666 Live Stream - YouTube - Microsoft Edge",
        );
        let s_other_edge = score_media_window_match(
            "MSEdge",
            "inkmate666 Live Stream - YouTube",
            r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
            "GitHub - Dashboard - Microsoft Edge",
        );
        let s_notepad = score_media_window_match(
            "MSEdge",
            "inkmate666 Live Stream - YouTube",
            r"C:\Windows\System32\notepad.exe",
            "notes.txt - Notepad",
        );
        assert!(s_exact > s_other_edge);
        assert!(s_other_edge > s_notepad);
        assert_eq!(s_notepad, 0);
    }

    #[test]
    fn prefers_playing_session_over_paused_current_session() {
        assert!(rank_media_session_priority(true, true) < rank_media_session_priority(true, false));
        assert!(
            rank_media_session_priority(true, false) < rank_media_session_priority(false, true)
        );
        assert!(
            rank_media_session_priority(false, true) < rank_media_session_priority(false, false)
        );
    }

    #[test]
    fn media_memory_limits_clamp_and_roundtrip() {
        set_media_memory_limits(16, 99);
        assert_eq!(media_memory_limits(), (64, 8));

        set_media_memory_limits(96, 2);
        assert_eq!(media_memory_limits(), (96, 2));

        set_media_memory_limits(128, 4);
        assert_eq!(media_memory_limits(), (128, 4));
    }

    #[test]
    fn track_metadata_changed_ignores_position_ticks_only() {
        let base = MediaTrackInfo {
            title: "Song A".into(),
            artist: "Artist A".into(),
            album: "Album A".into(),
            is_playing: true,
            source_app: "Spotify.exe".into(),
            position_secs: 10,
            duration_secs: 200,
            ..Default::default()
        };
        let ticked = MediaTrackInfo {
            position_secs: 11,
            ..base.clone()
        };
        assert!(!track_metadata_changed(&Some(base.clone()), &Some(ticked)));

        let paused = MediaTrackInfo {
            is_playing: false,
            ..base.clone()
        };
        assert!(track_metadata_changed(&Some(base.clone()), &Some(paused)));
        assert!(track_metadata_changed(&Some(base), &None));
        assert!(!track_metadata_changed(&None, &None));
    }

    #[test]
    fn parse_fallback_window_title_handles_spotify_vlc_and_edge() {
        assert_eq!(
            parse_fallback_window_title("spotify", "David Deejay, Dony - Sexy Thing"),
            Some(("Sexy Thing".into(), "David Deejay, Dony".into()))
        );
        assert_eq!(
            parse_fallback_window_title("Spotify.exe", "Spotify Free"),
            None
        );
        assert_eq!(
            parse_fallback_window_title("Spotify.exe", "Spotify Premium"),
            None
        );
        assert_eq!(parse_fallback_window_title("vlc", "VLC media player"), None);
        assert_eq!(
            parse_fallback_window_title("vlc", "Movie.mkv - VLC media player"),
            Some(("Movie.mkv".into(), String::new()))
        );
        assert_eq!(
            parse_fallback_window_title("msedge", "Lofi Hip Hop - YouTube - Microsoft Edge"),
            Some(("Lofi Hip Hop".into(), String::new()))
        );
    }

    #[test]
    fn media_source_matches_store_and_desktop_spotify_and_edge() {
        assert!(media_source_matches(
            "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify",
            "Spotify.exe"
        ));
        assert!(media_source_matches("Spotify.exe", "spotify"));
        assert!(media_source_matches(
            "AppleInc.AppleMusicWin_nzyj5cx40ttqa!App",
            "AppleMusic.exe"
        ));
        assert!(media_source_matches(
            "Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic",
            "wmplayer.exe"
        ));
        assert!(media_source_matches("MSEdge", "msedge.exe"));
        assert!(!media_source_matches("Spotify.exe", "msedge.exe"));
    }

    #[test]
    fn known_media_apps_registry_is_consistent_and_covers_popular_players() {
        let mut ids = std::collections::HashSet::new();
        for p in KNOWN_MEDIA_APPS {
            assert!(ids.insert(p.id), "duplicate MediaAppProfile id: {}", p.id);
            assert!(!p.display_name.trim().is_empty());
            assert!(!p.exe_stems.is_empty());
        }
        assert!(KNOWN_MEDIA_APPS.len() >= 40);

        let pretty = |src: &str| {
            MediaTrackInfo {
                source_app: src.into(),
                ..Default::default()
            }
            .pretty_source_app()
        };
        assert_eq!(
            pretty("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"),
            "Spotify"
        );
        assert_eq!(
            pretty("AppleInc.AppleMusicWin_nzyj5cx40ttqa!App"),
            "Apple Music"
        );
        assert_eq!(pretty("com.github.th-ch.youtube-music"), "YouTube Music");
        assert_eq!(pretty("TIDAL.exe"), "TIDAL");
        assert_eq!(pretty("Deezer.exe"), "Deezer");
        assert_eq!(pretty("YandexMusic.exe"), "Яндекс Музыка");
        assert_eq!(pretty("AIMP.exe"), "AIMP");
        assert_eq!(pretty("foobar2000.exe"), "foobar2000");
        assert_eq!(pretty("MusicBee.exe"), "MusicBee");
        assert_eq!(pretty("winamp.exe"), "Winamp");
        assert_eq!(pretty("PotPlayerMini64.exe"), "PotPlayer");
        assert_eq!(pretty("mpc-hc64.exe"), "MPC-HC");
        assert_eq!(pretty("mpc-be64.exe"), "MPC-BE");
        assert_eq!(
            pretty("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"),
            "Windows Media Player"
        );
        assert_eq!(pretty("kodi.exe"), "Kodi");
        assert_eq!(pretty("stremio.exe"), "Stremio");
        assert_eq!(pretty("Cider.exe"), "Cider");
        assert_eq!(pretty("Plexamp.exe"), "Plexamp");

        assert_eq!(
            parse_fallback_window_title("tidal", "Daft Punk - Instant Crush - TIDAL"),
            Some(("Instant Crush".into(), "Daft Punk".into()))
        );
        assert_eq!(
            parse_fallback_window_title("deezer", "Kavinsky - Nightcall - Deezer"),
            Some(("Nightcall".into(), "Kavinsky".into()))
        );
        assert_eq!(
            parse_fallback_window_title("aimp", "M83 - Midnight City - AIMP"),
            Some(("Midnight City".into(), "M83".into()))
        );
        assert_eq!(
            parse_fallback_window_title("mpc-hc64", "Interstellar.mkv - MPC-HC"),
            Some(("Interstellar.mkv".into(), String::new()))
        );
        assert_eq!(
            parse_fallback_window_title("potplayermini64", "Episode 01.mp4 - PotPlayer"),
            Some(("Episode 01.mp4".into(), String::new()))
        );
    }
}
