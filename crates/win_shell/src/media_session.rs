use crate::com_guard::ComApartmentGuard;
use crate::system_ops::{media_next, media_play_pause, media_prev};
use crate::windows_tracker::{
    enumerate_windows_on_all_desktops, find_windows_on_all_desktops, list_hidden_tray_windows,
    restore_window_from_tray,
};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};
use windows::core::implement;
use windows::Foundation::{EventRegistrationToken, TypedEventHandler};
use windows::Media::Control::{
    CurrentSessionChangedEventArgs, GlobalSystemMediaTransportControlsSession,
    GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus, MediaPropertiesChangedEventArgs,
    PlaybackInfoChangedEventArgs, SessionsChangedEventArgs, TimelinePropertiesChangedEventArgs,
};
use windows::Media::MediaPlaybackAutoRepeatMode;
use windows::Storage::Streams::{DataReader, IRandomAccessStreamReference};
use windows::Win32::Foundation::{FILETIME, HWND, LPARAM, WPARAM};
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, IAudioSessionControl, IAudioSessionManager2, IAudioSessionNotification,
    IAudioSessionNotification_Impl, IMMDeviceEnumerator, MMDeviceEnumerator,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::UI::WindowsAndMessaging::{IsIconic, PostMessageW};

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
    /// `Play` and `Pause` are for commands nobody has clicked: only the named player gets them.
    Play,
    Pause,
    Next,
    Previous,
    ToggleShuffle,
    CycleRepeat,
    SetShuffle(bool),
    SetRepeat(MediaRepeatMode),
}

/// Snapshot of a system media track (via Windows WinRT SMTC).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaTrackInfo {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub is_playing: bool,
    pub source_app: String,
    pub position_secs: u32,
    /// The position in milliseconds and the moment it was true, so it can be carried forward.
    pub position_sample: Option<(u32, Instant)>,
    pub duration_secs: u32,
    pub is_live: bool,
    pub playback_rate_x100: u16,
    pub play_pause_enabled: bool,
    pub prev_enabled: bool,
    pub next_enabled: bool,
    pub seek_enabled: bool,
    pub shuffle_supported: bool,
    pub is_shuffle: bool,
    pub repeat_supported: bool,
    pub repeat_mode: MediaRepeatMode,
    /// Changes with the picture of the cover, 0 without one. Browsers name the new track first and
    /// bring its cover later.
    pub cover_id: u64,
}

impl Default for MediaTrackInfo {
    fn default() -> Self {
        Self {
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            is_playing: false,
            source_app: String::new(),
            position_secs: 0,
            position_sample: None,
            duration_secs: 0,
            is_live: false,
            playback_rate_x100: 100,
            play_pause_enabled: true,
            prev_enabled: true,
            next_enabled: true,
            seek_enabled: false,
            shuffle_supported: false,
            is_shuffle: false,
            repeat_supported: false,
            repeat_mode: MediaRepeatMode::None,
            cover_id: 0,
        }
    }
}

impl MediaTrackInfo {
    /// Where the track is now, carried forward from the last sample.
    pub fn position_ms_now(&self) -> u32 {
        let (mut ms, at) = self.position_sample.map_or(
            (self.position_secs.saturating_mul(1000), None),
            |(ms, at)| (ms, Some(at)),
        );
        if let Some(at) = at.filter(|_| self.is_playing) {
            let elapsed = at.elapsed().as_millis() as u64;
            let played = elapsed * u64::from(self.playback_rate_x100.clamp(25, 400)) / 100;
            ms = ms.saturating_add(u32::try_from(played).unwrap_or(u32::MAX));
        }
        if self.duration_secs > 0 {
            ms = ms.min(self.duration_secs.saturating_mul(1000));
        }
        ms
    }
}

/// Formats a media timestamp as `M:SS` (or `H:MM:SS` for tracks >= 1 hour).
pub fn format_media_duration(secs: u32) -> String {
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Pure classifier returning `(position_ms, duration_secs, is_live)` from SMTC timeline ticks
/// (100ns units). Treats zero/inverted/sentinel durations (`>= 24h * 7`) and non-seekable live windows
/// as live streams instead of showing broken `0:00 / 0:00`.
#[allow(clippy::too_many_arguments)]
pub fn classify_live_stream_and_duration(
    pos_100ns: i64,
    start_100ns: i64,
    end_100ns: i64,
    min_seek_100ns: i64,
    max_seek_100ns: i64,
    is_playing: bool,
    delta_100ns: i64,
    playback_rate_x100: u16,
) -> (u32, u32, bool) {
    const MAX_VOD_100NS: i64 = 7 * 24 * 3600 * 10_000_000;
    let base = start_100ns.max(0);
    let raw_span = end_100ns.saturating_sub(base);
    let invalid_end = end_100ns <= base || raw_span <= 0 || raw_span > MAX_VOD_100NS;
    let non_seekable_live = max_seek_100ns > 0 && max_seek_100ns <= min_seek_100ns;
    if invalid_end || (raw_span <= 10_000_000 && non_seekable_live) {
        return (0, 0, true);
    }
    let mut adj_pos = pos_100ns.saturating_sub(base).max(0);
    if is_playing && delta_100ns > 0 && delta_100ns < 12 * 3600 * 10_000_000 {
        let rate_num = (playback_rate_x100.clamp(25, 400)) as i128;
        let scaled = ((delta_100ns as i128) * rate_num / 100) as i64;
        adj_pos = adj_pos.saturating_add(scaled.max(0));
    }
    adj_pos = adj_pos.min(raw_span);
    (
        (adj_pos / 10_000).clamp(0, u32::MAX as i64) as u32,
        (raw_span / 10_000_000).clamp(0, u32::MAX as i64) as u32,
        false,
    )
}

/// Returns `true` only when no explicit SMTC session matched (WASAPI-only fallback), preventing
/// a rejected transport command (e.g. disabled Next on a live stream) from hijacking another app.
/// `Play` and `Pause` never use the key: Windows gives it to whichever player is current.
/// Nor does any command once the chosen player is gone while another one is listed.
#[inline]
pub const fn should_fallback_to_global_media_key(
    cmd: MediaControlCmd,
    smtc_session_matched: bool,
    another_player_listed: bool,
) -> bool {
    !smtc_session_matched
        && !another_player_listed
        && !matches!(cmd, MediaControlCmd::Play | MediaControlCmd::Pause)
}

/// Rejects zero-area or decompression-bomb thumbnail headers before allocating WIC scaler buffers.
#[inline]
pub const fn validate_thumbnail_dimensions(src_w: u32, src_h: u32) -> bool {
    const MAX_THUMB_DIM: u32 = 4096;
    src_w > 1 && src_h > 1 && src_w <= MAX_THUMB_DIM && src_h <= MAX_THUMB_DIM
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
        aumid_tokens: &["plexamp", "plexhtpc", "plex."],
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
        exe_stems: &[
            "potplayermini64",
            "potplayermini",
            "potplayer64",
            "potplayer",
        ],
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
        aumid_tokens: &["msedge", "microsoft.microsoftedge"],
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
        exe_stems: &["yandex"],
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
        exe_stems: &[
            "discord",
            "discordptb",
            "discordcanary",
            "vesktop",
            "armcord",
        ],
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
    // 1. Exact stem match first (strip `package!` prefix and directory path before matching)
    let after_bang = clean.rsplit('!').next().unwrap_or(clean);
    let stem = after_bang
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(after_bang)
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
            let trimmed = self.source_app.trim();
            let base = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed);
            let no_bang = base.split('!').next().unwrap_or(base);
            let no_exe = no_bang.trim_end_matches(".exe").trim_end_matches(".EXE");
            let stripped = match no_exe.rsplit_once('_') {
                Some((prefix, suffix))
                    if suffix.len() == 13 && suffix.bytes().all(|b| b.is_ascii_alphanumeric()) =>
                {
                    // A package is named `Publisher.Product`: only the product means something.
                    prefix
                        .split_once('.')
                        .map_or(prefix, |(_, product)| product)
                }
                _ => no_exe,
            };
            if !stripped.is_empty() {
                stripped.to_string()
            } else {
                "Media Player".into()
            }
        } else {
            "Media Player".into()
        }
    }

    /// Formats compact `"Title — Artist"` (or just `"Title"` if artist is empty).
    pub fn display_line(&self, max_chars: usize) -> String {
        shorten_line(&self.full_line(), max_chars)
    }

    /// Names the cover of this track; another one means the picture has to be read again.
    pub fn cover_key(&self) -> String {
        format!(
            "{}\0{}\0{}\0{}",
            self.source_app, self.title, self.artist, self.cover_id
        )
    }

    /// The same track of the same player, whatever its state.
    pub fn is_same_track(&self, other: &Self) -> bool {
        self.source_app == other.source_app
            && self.title == other.title
            && self.artist == other.artist
    }

    pub fn full_line(&self) -> String {
        if self.artist.trim().is_empty() {
            self.title.trim().to_string()
        } else {
            format!("{} — {}", self.title.trim(), self.artist.trim())
        }
    }
}

/// Cuts `line` to `max_chars` characters, the ellipsis included.
pub fn shorten_line(line: &str, max_chars: usize) -> String {
    if line.chars().count() <= max_chars {
        return line.to_string();
    }
    let mut s: String = line.chars().take(max_chars.saturating_sub(1)).collect();
    s.push('…');
    s
}

/// The file of a cover, as the player handed it over (PNG/JPG/BMP).
fn read_smtc_thumbnail(thumb_ref: &IRandomAccessStreamReference) -> Option<Vec<u8>> {
    let stream = thumb_ref.OpenReadAsync().ok()?.get().ok()?;
    let size = stream.Size().ok()? as usize;
    if size == 0 || size > 4 * 1024 * 1024 {
        return None;
    }
    let reader = DataReader::CreateDataReader(&stream).ok()?;
    let loaded = reader.LoadAsync(size as u32).ok()?.get().ok()? as usize;
    if loaded == 0 || loaded != size {
        return None;
    }
    let mut raw_bytes = vec![0u8; loaded];
    reader.ReadBytes(&mut raw_bytes).ok()?;
    Some(raw_bytes)
}

fn cover_id_of(file: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    file.hash(&mut hasher);
    hasher.finish().max(1)
}

/// The `cover_id` of what `source_app` shows now.
fn read_cover_id(
    manager: &GlobalSystemMediaTransportControlsSessionManager,
    source_app: &str,
) -> u64 {
    let read = || {
        let sessions = manager.GetSessions().ok()?;
        let session = (0..sessions.Size().ok()?.min(24))
            .filter_map(|i| sessions.GetAt(i).ok())
            .find(|s| {
                s.SourceAppUserModelId()
                    .is_ok_and(|id| id.to_string().eq_ignore_ascii_case(source_app))
            })?;
        let props = session.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
        read_smtc_thumbnail(&props.Thumbnail().ok()?)
    };
    read().map_or(0, |file| cover_id_of(&file))
}

/// Decodes a cover into a crisp square premultiplied BGRA8 bitmap via WIC (`max_dim` at most).
fn decode_cover(file: &[u8], max_dim: u32) -> Option<MediaThumbnail> {
    let (w, h, pixels) =
        crate::wic_decode::decode_bytes_fit(file, max_dim, 16, validate_thumbnail_dimensions)?;
    let any_opaque = pixels.as_chunks::<4>().0.iter().any(|px| px[3] > 8);
    any_opaque.then_some((w, h, pixels))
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
    let play_pause_enabled = controls
        .as_ref()
        .map(|c| {
            c.IsPlayPauseToggleEnabled().unwrap_or(false)
                || c.IsPlayEnabled().unwrap_or(false)
                || c.IsPauseEnabled().unwrap_or(false)
        })
        .unwrap_or(true);
    let prev_enabled = controls
        .as_ref()
        .and_then(|c| c.IsPreviousEnabled().ok())
        .unwrap_or(true);
    let next_enabled = controls
        .as_ref()
        .and_then(|c| c.IsNextEnabled().ok())
        .unwrap_or(true);
    let seek_enabled_raw = controls
        .as_ref()
        .and_then(|c| c.IsPlaybackPositionEnabled().ok())
        .unwrap_or(false);
    let shuffle_supported = controls
        .as_ref()
        .and_then(|c| c.IsShuffleEnabled().ok())
        .unwrap_or(false);
    let repeat_supported = controls
        .as_ref()
        .and_then(|c| c.IsRepeatEnabled().ok())
        .unwrap_or(false);
    let playback_rate_x100 = playback
        .PlaybackRate()
        .ok()
        .and_then(|r| r.Value().ok())
        .filter(|r| r.is_finite() && *r > 0.0)
        .map(|r| (r * 100.0).round().clamp(25.0, 400.0) as u16)
        .unwrap_or(100);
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
    if artist.trim().is_empty() {
        artist = props
            .as_ref()
            .and_then(|p| p.AlbumArtist().ok())
            .map(|s| s.to_string())
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                props
                    .as_ref()
                    .and_then(|p| p.Subtitle().ok())
                    .map(|s| s.to_string())
                    .filter(|s| !s.trim().is_empty())
            })
            .unwrap_or_default();
    }
    let mut album = props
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
            title = std::mem::take(&mut album);
        } else if !artist.trim().is_empty() {
            title = std::mem::take(&mut artist);
        } else if is_playing {
            let wins = enumerate_windows_on_all_desktops();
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

    let (position_ms, duration_secs, is_live) = session
        .GetTimelineProperties()
        .ok()
        .map(|tl| {
            let pos_100ns = tl.Position().map(|t| t.Duration).unwrap_or(0);
            let start_100ns = tl.StartTime().map(|t| t.Duration).unwrap_or(0);
            let end_100ns = tl.EndTime().map(|t| t.Duration).unwrap_or(0);
            let min_seek_100ns = tl.MinSeekTime().map(|t| t.Duration).unwrap_or(0);
            let max_seek_100ns = tl.MaxSeekTime().map(|t| t.Duration).unwrap_or(0);
            let delta_100ns = tl
                .LastUpdatedTime()
                .ok()
                .filter(|lu| lu.UniversalTime > 0)
                .map(|lu| {
                    let ft: FILETIME = unsafe { GetSystemTimeAsFileTime() };
                    let now_100ns =
                        ((ft.dwHighDateTime as i64) << 32) | (ft.dwLowDateTime as u32 as i64);
                    now_100ns.saturating_sub(lu.UniversalTime)
                })
                .unwrap_or(0);
            classify_live_stream_and_duration(
                pos_100ns,
                start_100ns,
                end_100ns,
                min_seek_100ns,
                max_seek_100ns,
                is_playing,
                delta_100ns,
                playback_rate_x100,
            )
        })
        .unwrap_or((0, 0, is_playing));
    let sampled_at = Instant::now();
    let seek_enabled = seek_enabled_raw && !is_live && duration_secs > 0;

    let cover = include_thumbnail
        .then(|| read_smtc_thumbnail(&props.as_ref()?.Thumbnail().ok()?))
        .flatten();
    let cover_id = cover.as_deref().map_or(0, cover_id_of);
    let max_px = MEDIA_ARTWORK_MAX_PX.load(Ordering::Relaxed);
    let thumbnail = cover.and_then(|file| decode_cover(&file, max_px));

    Some(MediaSessionItem {
        info: MediaTrackInfo {
            title: title.trim().to_string(),
            artist: artist.trim().to_string(),
            album: album.trim().to_string(),
            is_playing,
            source_app,
            position_secs: position_ms / 1000,
            position_sample: Some((position_ms, sampled_at)),
            duration_secs,
            is_live,
            playback_rate_x100,
            play_pause_enabled,
            prev_enabled,
            next_enabled,
            seek_enabled,
            shuffle_supported,
            is_shuffle,
            repeat_supported,
            repeat_mode,
            cover_id,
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
        let wins = open_wins_cache.get_or_insert_with(enumerate_windows_on_all_desktops);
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

/// The player the user switched to in the Island.
struct MediaPick {
    source: String,
    /// Who was playing at the last read.
    playing: Vec<String>,
}

static MEDIA_PICK: Mutex<Option<MediaPick>> = Mutex::new(None);
/// Every SMTC player of the last read, with its playing state.
static MEDIA_SOURCES: Mutex<Vec<(String, bool)>> = Mutex::new(Vec::new());

fn has_source(list: &[String], source: &str) -> bool {
    list.iter().any(|s| s.eq_ignore_ascii_case(source))
}

/// The pick holds while its player plays. A paused one gives way once another player starts.
fn pick_survives(source: &str, before: &[String], now: &[String]) -> bool {
    has_source(now, source) || now.iter().all(|s| has_source(before, s))
}

/// The picked player ranks above every other one.
fn picked_rank(rank: u8, source: &str, picked: Option<&str>) -> u8 {
    match picked {
        Some(p) if p.eq_ignore_ascii_case(source) => 0,
        _ => rank + 1,
    }
}

fn picked_media_source() -> Option<String> {
    MEDIA_PICK
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|p| p.source.clone()))
}

/// Stores the list for the switcher and returns the picked player while its pick holds.
fn remember_media_sources(sessions: &[MediaTrackInfo]) -> Option<MediaTrackInfo> {
    let playing: Vec<String> = sessions
        .iter()
        .filter(|s| s.is_playing)
        .map(|s| s.source_app.clone())
        .collect();
    if let Ok(mut seen) = MEDIA_SOURCES.lock() {
        seen.clear();
        for s in sessions {
            if !seen
                .iter()
                .any(|(id, _)| id.eq_ignore_ascii_case(&s.source_app))
            {
                seen.push((s.source_app.clone(), s.is_playing));
            }
        }
    }
    let mut pick = MEDIA_PICK.lock().ok()?;
    let current = pick.as_mut()?;
    if !pick_survives(&current.source, &current.playing, &playing) {
        *pick = None;
        return None;
    }
    current.playing = playing;
    // A closed player keeps its pick and comes back with it.
    sessions
        .iter()
        .find(|s| s.source_app.eq_ignore_ascii_case(&current.source))
        .cloned()
}

/// The players in the order the switcher goes through them.
fn media_source_ids() -> Vec<String> {
    MEDIA_SOURCES
        .lock()
        .map(|s| s.iter().map(|(id, _)| id.clone()).collect())
        .unwrap_or_default()
}

/// How many players the Island can switch between.
pub fn media_source_count() -> usize {
    MEDIA_SOURCES.lock().map(|s| s.len()).unwrap_or(0)
}

/// Makes the player after `current` the one every surface shows and controls.
///
/// shortcut: players without system media controls are not in the cycle; add the Core Audio
/// fallback list here if someone misses one.
pub fn pick_next_media_source(current: &str) {
    let Ok(seen) = MEDIA_SOURCES.lock() else {
        return;
    };
    if seen.len() < 2 {
        return;
    }
    let next = seen
        .iter()
        .position(|(id, _)| id.eq_ignore_ascii_case(current))
        .map_or(0, |i| (i + 1) % seen.len());
    if let Ok(mut pick) = MEDIA_PICK.lock() {
        *pick = Some(MediaPick {
            source: seen[next].0.clone(),
            playing: seen
                .iter()
                .filter(|(_, playing)| *playing)
                .map(|(id, _)| id.clone())
                .collect(),
        });
    }
    drop(seen);
    poke_active_media_session_monitor();
}

/// How long the last track stays while the players report none.
const TRACK_GAP: Duration = Duration::from_millis(1500);

/// Players report no track for a moment between two songs. Returns how much longer the last one is
/// to be kept, `None` when what the players say now counts.
fn track_gap_left(
    last: &Option<MediaTrackInfo>,
    next: &Option<MediaTrackInfo>,
    since: &mut Option<Instant>,
    now: Instant,
) -> Option<Duration> {
    let has_track = |t: &Option<MediaTrackInfo>| t.as_ref().is_some_and(MediaTrackInfo::has_track);
    if has_track(next) || !has_track(last) {
        *since = None;
        return None;
    }
    let started = *since.get_or_insert(now);
    TRACK_GAP
        .checked_sub(now.saturating_duration_since(started))
        .filter(|left| !left.is_zero())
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
    let mut cur_queried = false;
    let mut all: Vec<MediaTrackInfo> = Vec::new();
    if let Ok(sessions) = manager.GetSessions() {
        let count = sessions.Size().unwrap_or(0).min(24);
        for i in 0..count {
            if let Ok(sess) = sessions.GetAt(i) {
                if let Some(item) = extract_session_info(&sess, false) {
                    smtc_sources.push(item.info.source_app.clone());
                    all.push(item.info.clone());
                    let is_cur = !cur_source.is_empty()
                        && item.info.source_app.eq_ignore_ascii_case(&cur_source);
                    if is_cur {
                        cur_queried = true;
                    }
                    let rank = rank_media_session_priority(item.info.is_playing, is_cur);
                    if best.as_ref().map(|(r, _)| rank < *r).unwrap_or(true) {
                        best = Some((rank, item.info));
                    }
                }
            }
        }
    }
    if !cur_queried {
        if let Some(cs) = cur_sess {
            if let Some(item) = extract_session_info(&cs, false) {
                smtc_sources.push(item.info.source_app.clone());
                all.push(item.info.clone());
                let rank = rank_media_session_priority(item.info.is_playing, true);
                if best.as_ref().map(|(r, _)| rank < *r).unwrap_or(true) {
                    best = Some((rank, item.info));
                }
            }
        }
    }
    if let Some(picked) = remember_media_sources(&all) {
        return Some(picked);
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

            let mut candidates: Vec<(
                u8,
                GlobalSystemMediaTransportControlsSession,
                MediaTrackInfo,
            )> = Vec::new();
            if let Ok(sessions) = mgr.GetSessions() {
                let count = sessions.Size().unwrap_or(0).min(24);
                for i in 0..count {
                    if let Ok(sess) = sessions.GetAt(i) {
                        if let Some(item) = extract_session_info(&sess, false) {
                            let is_cur = !cur_source.is_empty()
                                && item.info.source_app.eq_ignore_ascii_case(&cur_source);
                            let rank = rank_media_session_priority(item.info.is_playing, is_cur);
                            candidates.push((rank, sess, item.info));
                        }
                    }
                }
            }
            if let Some(cs) = cur_sess {
                if let Some(item) = extract_session_info(&cs, false) {
                    let dup = candidates.iter().any(|(_, _, existing)| {
                        existing
                            .source_app
                            .eq_ignore_ascii_case(&item.info.source_app)
                            && existing.title == item.info.title
                    });
                    if !dup {
                        let rank = rank_media_session_priority(item.info.is_playing, true);
                        candidates.push((rank, cs, item.info));
                    }
                }
            }
            candidates.sort_by_key(|(rank, _, _)| *rank);
            let max_sessions = MEDIA_MAX_SESSIONS.load(Ordering::Relaxed);
            for (_, sess, info) in candidates.into_iter().take(max_sessions) {
                out.push(with_cover(&sess, info));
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

/// The track is read anew together with its cover: read apart, a skip in between would give a track
/// the cover of the next one.
fn with_cover(
    session: &GlobalSystemMediaTransportControlsSession,
    info: MediaTrackInfo,
) -> MediaSessionItem {
    extract_session_info(session, true).unwrap_or(MediaSessionItem {
        info,
        thumbnail: None,
    })
}

/// The newest cover a surface waits for. An older read still under way is forgotten, so quick skips
/// end with the cover of the last track.
pub struct CoverRequest {
    wanted: Mutex<Option<String>>,
}

impl CoverRequest {
    #[allow(clippy::new_without_default)]
    pub const fn new() -> Self {
        Self {
            wanted: Mutex::new(None),
        }
    }

    /// `false` when `key` is being read already.
    fn begin(&self, key: &str) -> bool {
        let mut wanted = self.wanted.lock().unwrap_or_else(|e| e.into_inner());
        if wanted.as_deref() == Some(key) {
            return false;
        }
        *wanted = Some(key.to_string());
        true
    }

    /// `true` when `key` is still the one to show.
    fn finish(&self, key: &str) -> bool {
        let mut wanted = self.wanted.lock().unwrap_or_else(|e| e.into_inner());
        let newest = wanted.as_deref() == Some(key);
        if newest {
            *wanted = None;
        }
        newest
    }

    /// Nobody waits any more.
    pub fn cancel(&self) {
        *self.wanted.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// Reads the player on a worker and calls `done` there, unless a newer request came meanwhile.
    pub fn start(
        &'static self,
        key: String,
        done: impl FnOnce(String, Option<MediaSessionItem>) + Send + 'static,
    ) {
        if !self.begin(&key) {
            return;
        }
        let worker = thread::Builder::new()
            .name("glass-cover".into())
            .spawn(move || {
                let item = query_primary_media_with_artwork();
                if self.finish(&key) {
                    done(key, item);
                }
            });
        if let Err(e) = worker {
            self.cancel();
            glass_core::logging::log_msg(
                glass_core::LogLevel::Warn,
                "media",
                &format!("Cover not read: {e}"),
            );
        }
    }
}

/// One answer for everybody who asks at the same time.
struct SharedQuery<T> {
    waiting: AtomicUsize,
    /// The last answer and when its query began. Kept only while somebody waits for it.
    last: Mutex<Option<(Instant, T)>>,
}

impl<T: Clone> SharedQuery<T> {
    const fn new() -> Self {
        Self {
            waiting: AtomicUsize::new(0),
            last: Mutex::new(None),
        }
    }

    /// Never returns an answer older than the call itself.
    fn get(&self, query: impl FnOnce() -> T) -> T {
        let asked = Instant::now();
        // Relaxed: the counter publishes nothing, the answer is guarded by the lock.
        self.waiting.fetch_add(1, Ordering::Relaxed);
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        let ready = last
            .as_ref()
            .filter(|(began, _)| *began >= asked)
            .map(|(_, answer)| answer.clone());
        let answer = ready.unwrap_or_else(|| {
            let began = Instant::now();
            let answer = query();
            *last = Some((began, answer.clone()));
            answer
        });
        if self.waiting.fetch_sub(1, Ordering::Relaxed) == 1 {
            *last = None;
        }
        answer
    }
}

/// Fast query returning only the primary/active SMTC session with decoded artwork thumbnail
/// (used by Sound Flyout, Media Banner & Widgets for instant load). A new track makes the Islands,
/// the banner and the widgets ask together, so they share the query. Call it on a worker thread.
pub fn query_primary_media_with_artwork() -> Option<MediaSessionItem> {
    static SHARED: SharedQuery<Option<MediaSessionItem>> = SharedQuery::new();
    SHARED.get(query_primary_media_now)
}

fn query_primary_media_now() -> Option<MediaSessionItem> {
    run_media_mta(|| {
        let mut best: Option<(
            u8,
            GlobalSystemMediaTransportControlsSession,
            MediaTrackInfo,
        )> = None;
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
            let picked = picked_media_source();

            if let Ok(sessions) = mgr.GetSessions() {
                let count = sessions.Size().unwrap_or(0).min(24);
                for i in 0..count {
                    if let Ok(sess) = sessions.GetAt(i) {
                        if let Some(item) = extract_session_info(&sess, false) {
                            smtc_sources.push(item.info.source_app.clone());
                            let is_cur = !cur_source.is_empty()
                                && item.info.source_app.eq_ignore_ascii_case(&cur_source);
                            let rank = picked_rank(
                                rank_media_session_priority(item.info.is_playing, is_cur),
                                &item.info.source_app,
                                picked.as_deref(),
                            );
                            if best.as_ref().map(|(r, _, _)| rank < *r).unwrap_or(true) {
                                best = Some((rank, sess, item.info));
                            }
                        }
                    }
                }
            }
            if let Some(cs) = cur_sess {
                if let Some(item) = extract_session_info(&cs, false) {
                    smtc_sources.push(item.info.source_app.clone());
                    let rank = picked_rank(
                        rank_media_session_priority(item.info.is_playing, true),
                        &item.info.source_app,
                        picked.as_deref(),
                    );
                    if best.as_ref().map(|(r, _, _)| rank < *r).unwrap_or(true) {
                        best = Some((rank, cs, item.info));
                    }
                }
            }
        }
        // Rank 0 is the picked player, which the Core Audio fallback must not replace.
        let keep_smtc = best
            .as_ref()
            .is_some_and(|(r, _, info)| *r == 0 || info.is_playing);
        if !keep_smtc {
            if let Some(fb) = query_wasapi_media_fallback(&smtc_sources)
                .into_iter()
                .next()
            {
                return Some(fb);
            }
        }
        best.map(|(_, sess, info)| with_cover(&sess, info))
    })
    .flatten()
}

type MediaCmdPayload = (
    String,
    MediaControlCmd,
    Option<Box<dyn FnOnce(bool) + Send>>,
);
static MEDIA_SEEK_WORKER: OnceLock<glass_core::LatestValueWorker<(String, u32)>> = OnceLock::new();
static MEDIA_CMD_TX: OnceLock<Mutex<Sender<MediaCmdPayload>>> = OnceLock::new();
static ACTIVE_MEDIA_WAKE: OnceLock<
    Mutex<Option<std::sync::Weak<(Mutex<MediaWakeState>, Condvar)>>>,
> = OnceLock::new();

/// Wakes the currently active `MediaSessionService` monitor (if running) so SMTC changes
/// propagate immediately to TopBar, Glass Island, and Control Center with zero polling.
pub fn poke_active_media_session_monitor() {
    let weak = ACTIVE_MEDIA_WAKE
        .get_or_init(|| Mutex::new(None))
        .lock()
        .ok()
        .and_then(|g| g.clone());
    if let Some(arc) = weak.and_then(|w| w.upgrade()) {
        signal_media_wake(&arc);
    }
}

/// The session of the named player, a playing one first. `None` when that player is gone: its
/// command must not reach another one.
fn pick_session(sessions: &[(String, bool)], target: &str) -> Option<usize> {
    let mut paused = None;
    for (i, (id, playing)) in sessions.iter().enumerate() {
        if media_source_matches(id, target) {
            if *playing {
                return Some(i);
            }
            paused = paused.or(Some(i));
        }
    }
    paused
}

/// Where a command goes. The current session of Windows only when no player is named.
fn command_session(
    mgr: &GlobalSystemMediaTransportControlsSessionManager,
    target: &str,
) -> Option<GlobalSystemMediaTransportControlsSession> {
    let current = mgr.GetCurrentSession().ok();
    if target.is_empty() {
        return current;
    }
    let mut sessions = Vec::new();
    if let Ok(list) = mgr.GetSessions() {
        let count = list.Size().unwrap_or(0).min(24);
        sessions.extend((0..count).filter_map(|i| list.GetAt(i).ok()));
    }
    // The list does not always have the current one.
    sessions.extend(current);
    let known: Vec<(String, bool)> = sessions
        .iter()
        .map(|sess| {
            let id = sess
                .SourceAppUserModelId()
                .map(|s| s.to_string())
                .unwrap_or_default();
            let playing = sess.GetPlaybackInfo().and_then(|p| p.PlaybackStatus())
                == Ok(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing);
            (id, playing)
        })
        .collect();
    pick_session(&known, target).map(|i| sessions.swap_remove(i))
}

fn execute_seek_with_manager(
    mgr: &GlobalSystemMediaTransportControlsSessionManager,
    target: &str,
    position_secs: u32,
) -> bool {
    let ticks_100ns = (position_secs as i64) * 10_000_000;
    if let Some(sess) = command_session(mgr, target) {
        if let Ok(op) = sess.TryChangePlaybackPositionAsync(ticks_100ns) {
            return op.get().unwrap_or(false);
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

/// Sends a media transport command directly to a specific SMTC session by `source_app`,
/// falling back to global media keys for play/pause/next/prev if not found.
/// Returns `true` when the target session accepted the command.
pub fn control_media_session_with_result(source_app: &str, cmd: MediaControlCmd) -> bool {
    let target = source_app.to_string();
    let handled = run_media_mta(move || {
        let mut ok = false;
        let mut smtc_matched = false;
        let mut other_listed = false;
        if let Some(mgr) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
            .ok()
            .and_then(|op| op.get().ok())
        {
            let found = command_session(&mgr, &target);
            other_listed = found.is_none()
                && !target.is_empty()
                // The current session is not always among the listed ones.
                && (mgr
                    .GetSessions()
                    .and_then(|s| s.Size())
                    .is_ok_and(|n| n > 0)
                    || mgr.GetCurrentSession().is_ok());
            if let Some(sess) = found {
                smtc_matched = true;
                ok = match cmd {
                    MediaControlCmd::TogglePlayPause => sess
                        .TryTogglePlayPauseAsync()
                        .ok()
                        .and_then(|op| op.get().ok())
                        .unwrap_or(false),
                    MediaControlCmd::Play => sess
                        .TryPlayAsync()
                        .ok()
                        .and_then(|op| op.get().ok())
                        .unwrap_or(false),
                    MediaControlCmd::Pause => sess
                        .TryPauseAsync()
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
                    MediaControlCmd::SetShuffle(enable) => sess
                        .TryChangeShuffleActiveAsync(enable)
                        .ok()
                        .and_then(|op| op.get().ok())
                        .unwrap_or(false),
                    MediaControlCmd::SetRepeat(mode) => {
                        let next = match mode {
                            MediaRepeatMode::None => MediaPlaybackAutoRepeatMode::None,
                            MediaRepeatMode::List => MediaPlaybackAutoRepeatMode::List,
                            MediaRepeatMode::Track => MediaPlaybackAutoRepeatMode::Track,
                        };
                        sess.TryChangeAutoRepeatModeAsync(next)
                            .ok()
                            .and_then(|op| op.get().ok())
                            .unwrap_or(false)
                    }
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
        (ok, smtc_matched, other_listed)
    })
    .unwrap_or((false, false, false));

    if !handled.0 && should_fallback_to_global_media_key(cmd, handled.1, handled.2) {
        match cmd {
            MediaControlCmd::TogglePlayPause => {
                media_play_pause();
                return true;
            }
            MediaControlCmd::Next => {
                media_next();
                return true;
            }
            MediaControlCmd::Previous => {
                media_prev();
                return true;
            }
            MediaControlCmd::Play
            | MediaControlCmd::Pause
            | MediaControlCmd::ToggleShuffle
            | MediaControlCmd::CycleRepeat
            | MediaControlCmd::SetShuffle(_)
            | MediaControlCmd::SetRepeat(_) => {}
        }
    }
    handled.0
}

/// Sends a media transport command (`TogglePlayPause`, `Next`, `Previous`, `ToggleShuffle`, `CycleRepeat`).
pub fn control_media_session(source_app: &str, cmd: MediaControlCmd) {
    let _ = control_media_session_with_result(source_app, cmd);
}

/// Non-blocking media transport command dispatched on a single persistent worker, with optional
/// completion callback receiving the WinRT success boolean.
pub fn control_media_session_async_notify(
    source_app: &str,
    cmd: MediaControlCmd,
    on_done: Option<Box<dyn FnOnce(bool) + Send>>,
) {
    let tx_lock = MEDIA_CMD_TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<MediaCmdPayload>();
        let _ = thread::Builder::new()
            .name("glass-media-cmd".into())
            .spawn(move || {
                let _com = ComApartmentGuard::init_mta().ok();
                while let Ok((target, c, cb)) = rx.recv() {
                    let ok = control_media_session_with_result(&target, c);
                    if let Some(f) = cb {
                        f(ok);
                    }
                }
            });
        Mutex::new(tx)
    });
    if let Ok(tx) = tx_lock.lock() {
        let _ = tx.send((source_app.to_string(), cmd, on_done));
    }
}

/// Non-blocking fire-and-forget media transport command dispatched on a single persistent worker.
pub fn control_media_session_async(source_app: &str, cmd: MediaControlCmd) {
    control_media_session_async_notify(source_app, cmd, None);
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
    let live = find_windows_on_all_desktops();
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
                crate::window_control::restore_window(h);
            }
            crate::window_control::bring_to_front(h);
        }
        return true;
    }

    false
}

/// A position this far from where the last sample said it would be is a seek, not clock drift.
const SEEK_JUMP_MS: i64 = 1_500;

/// `true` when the player moved to another place in the track, which nothing else reports.
pub fn position_jumped(prev: &Option<MediaTrackInfo>, next: &Option<MediaTrackInfo>) -> bool {
    let (Some(a), Some(b)) = (prev, next) else {
        return false;
    };
    let (Some((a_ms, a_at)), Some((b_ms, b_at))) = (a.position_sample, b.position_sample) else {
        return false;
    };
    let mut expected = i64::from(a_ms);
    if a.is_playing {
        let elapsed = b_at.saturating_duration_since(a_at).as_millis() as i64;
        expected += elapsed * i64::from(a.playback_rate_x100) / 100;
    }
    (i64::from(b_ms) - expected).abs() > SEEK_JUMP_MS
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
                || a.is_live != b.is_live
                || a.playback_rate_x100 != b.playback_rate_x100
                || a.play_pause_enabled != b.play_pause_enabled
                || a.prev_enabled != b.prev_enabled
                || a.next_enabled != b.next_enabled
                || a.seek_enabled != b.seek_enabled
                || a.shuffle_supported != b.shuffle_supported
                || a.is_shuffle != b.is_shuffle
                || a.repeat_supported != b.repeat_supported
                || a.repeat_mode != b.repeat_mode
                || a.cover_id != b.cover_id
        }
        _ => true,
    }
}

/// Counts the reports of a new title or cover, of any player.
static MEDIA_PROPS_CHANGES: AtomicU32 = AtomicU32::new(0);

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

/// `true` when Windows reports every change by itself. Otherwise the monitor looks again every few
/// seconds: a seek in the player, for example, comes only with the timeline event.
fn events_cover_everything(
    manager_events: bool,
    sessions_listed: bool,
    sessions: impl IntoIterator<Item = [bool; 3]>,
) -> bool {
    manager_events && sessions_listed && sessions.into_iter().all(|events| events == [true; 3])
}

struct TrackedSessionSub {
    _source_id: String,
    session: GlobalSystemMediaTransportControlsSession,
    props_token: Option<EventRegistrationToken>,
    playback_token: Option<EventRegistrationToken>,
    timeline_token: Option<EventRegistrationToken>,
}

impl TrackedSessionSub {
    fn events(&self) -> [bool; 3] {
        [
            self.props_token.is_some(),
            self.playback_token.is_some(),
            self.timeline_token.is_some(),
        ]
    }

    fn unsubscribe(self) {
        if let Some(tok) = self.props_token {
            let _ = self.session.RemoveMediaPropertiesChanged(tok);
        }
        if let Some(tok) = self.playback_token {
            let _ = self.session.RemovePlaybackInfoChanged(tok);
        }
        if let Some(tok) = self.timeline_token {
            let _ = self.session.RemoveTimelinePropertiesChanged(tok);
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
                MEDIA_PROPS_CHANGES.fetch_add(1, Ordering::AcqRel);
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
    let w3 = Arc::clone(wake_pair);
    let timeline_token = session
        .TimelinePropertiesChanged(&TypedEventHandler::<
            GlobalSystemMediaTransportControlsSession,
            TimelinePropertiesChangedEventArgs,
        >::new(move |_, _| {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                signal_media_wake(&w3);
            }));
            Ok(())
        }))
        .ok();
    TrackedSessionSub {
        _source_id: source_id,
        session,
        props_token,
        playback_token,
        timeline_token,
    }
}

/// Event-driven background worker monitoring Windows System Media Transport Controls (SMTC)
/// across ALL active/idle sessions plus Core Audio session notifications.
/// Uses WinRT `CurrentSessionChanged` / `SessionsChanged` / `MediaPropertiesChanged` /
/// `PlaybackInfoChanged` push events so idle & playing CPU usage is 0% (zero 900ms polling).
pub struct MediaSessionService {
    current: Arc<Mutex<Option<MediaTrackInfo>>>,
    wake_pair: Arc<(Mutex<MediaWakeState>, Condvar)>,
    handle: std::sync::Mutex<Option<thread::JoinHandle<()>>>,
    notify_hwnd: isize,
    notify_msg: u32,
    suspended: AtomicBool,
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
        let handle = spawn_media_monitor(&current, &wake_pair, notify_hwnd, notify_msg);
        if let Ok(mut slot) = ACTIVE_MEDIA_WAKE.get_or_init(|| Mutex::new(None)).lock() {
            *slot = Some(Arc::downgrade(&wake_pair));
        }

        Self {
            current,
            wake_pair,
            handle: std::sync::Mutex::new(handle),
            notify_hwnd,
            notify_msg,
            suspended: AtomicBool::new(false),
        }
    }

    /// Stops and joins the SMTC/audio monitor worker. Idempotent; shared across bars through `Rc`.
    /// Unsubscribes all WinRT/Core Audio events inside the worker before it exits.
    pub fn suspend(&self) {
        if self.suspended.swap(true, Ordering::AcqRel) {
            return;
        }
        if let Ok(mut slot) = ACTIVE_MEDIA_WAKE.get_or_init(|| Mutex::new(None)).lock() {
            if slot
                .as_ref()
                .map(|w| std::ptr::eq(w.as_ptr(), Arc::as_ptr(&self.wake_pair)))
                .unwrap_or(false)
            {
                *slot = None;
            }
        }
        if let Ok(mut g) = self.wake_pair.0.lock() {
            g.stopped = true;
            self.wake_pair.1.notify_all();
        }
        let mut handle = match self.handle.lock() {
            Ok(h) => h,
            Err(_) => {
                glass_core::logging::log_msg(
                    glass_core::LogLevel::Warn,
                    "media",
                    "media monitor handle lock is poisoned",
                );
                return;
            }
        };
        if let Some(join) = handle.take() {
            if join.join().is_err() {
                glass_core::logging::log_msg(
                    glass_core::LogLevel::Warn,
                    "media",
                    "media monitor worker panicked",
                );
            }
        }
        if let Ok(mut cur) = self.current.lock() {
            *cur = None;
        }
    }

    /// Starts a fresh SMTC/audio monitor worker after a suspend. Idempotent.
    pub fn resume(&self) {
        if !self.suspended.swap(false, Ordering::AcqRel) {
            return;
        }
        let mut handle = match self.handle.lock() {
            Ok(h) => h,
            Err(_) => {
                glass_core::logging::log_msg(
                    glass_core::LogLevel::Warn,
                    "media",
                    "media monitor handle lock is poisoned",
                );
                return;
            }
        };
        if handle.is_some() {
            return;
        }
        if let Ok(mut g) = self.wake_pair.0.lock() {
            g.stopped = false;
            g.dirty = true;
            g.sessions_dirty = true;
        }
        if let Ok(mut slot) = ACTIVE_MEDIA_WAKE.get_or_init(|| Mutex::new(None)).lock() {
            *slot = Some(Arc::downgrade(&self.wake_pair));
        }
        *handle = spawn_media_monitor(
            &self.current,
            &self.wake_pair,
            self.notify_hwnd,
            self.notify_msg,
        );
    }

    pub fn current(&self) -> Option<MediaTrackInfo> {
        self.current.lock().ok().and_then(|g| g.clone())
    }

    /// Wakes the background monitor immediately (e.g., when a known media player window becomes
    /// foreground or changes its title) with zero polling overhead.
    pub fn poke(&self) {
        if !self.suspended.load(Ordering::Acquire) {
            signal_media_wake(&self.wake_pair);
        }
    }
}

impl Drop for MediaSessionService {
    fn drop(&mut self) {
        self.suspend();
    }
}

fn spawn_media_monitor(
    current: &Arc<Mutex<Option<MediaTrackInfo>>>,
    wake_pair: &Arc<(Mutex<MediaWakeState>, Condvar)>,
    notify_hwnd: isize,
    notify_msg: u32,
) -> Option<thread::JoinHandle<()>> {
    let cur_bg = Arc::clone(current);
    let wake_bg = Arc::clone(wake_pair);

    thread::Builder::new()
        .name("glass-smtc-monitor".into())
        .spawn(move || {
            let Ok(_com) = ComApartmentGuard::init_mta() else {
                return;
            };
            {
                // Optional Core Audio session creation push notifier (wakes worker when
                // players like Spotify open an audio stream even if SMTC is disabled).
                let audio_sub: Option<(IAudioSessionManager2, IAudioSessionNotification)> = unsafe {
                    let enumerator: Option<IMMDeviceEnumerator> =
                        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok();
                    enumerator
                        .and_then(|e| e.GetDefaultAudioEndpoint(eRender, eMultimedia).ok())
                        .and_then(|d| d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None).ok())
                        .and_then(|mgr| {
                            let notifier: IAudioSessionNotification = AudioSessionWakeNotifier {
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
                        >::new(move |_, _| {
                            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                signal_media_sessions_changed(&w_cur);
                            }));
                            Ok(())
                        }))
                        .ok();
                    let w_sess = Arc::clone(&wake_bg);
                    let sess_tok = mgr
                        .SessionsChanged(&TypedEventHandler::<
                            GlobalSystemMediaTransportControlsSessionManager,
                            SessionsChangedEventArgs,
                        >::new(move |_, _| {
                            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                signal_media_sessions_changed(&w_sess);
                            }));
                            Ok(())
                        }))
                        .ok();
                    let mgr_events_ok = cur_tok.is_some() && sess_tok.is_some();

                    let mut tracked: Vec<TrackedSessionSub> = Vec::new();
                    let mut last: Option<MediaTrackInfo> = None;
                    let mut gap_since: Option<Instant> = None;
                    let mut last_sources: Vec<String> = Vec::new();
                    // The cover is read again only after a report of a new title or cover.
                    let mut cover_read: Option<(String, u32)> = None;
                    let mut cover_id = 0;
                    let mut sessions_listed = false;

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
                            // No players is a normal answer, an error is not.
                            let listed = mgr
                                .GetSessions()
                                .and_then(|sessions| Ok((sessions.Size()?, sessions)));
                            sessions_listed = listed.is_ok();
                            if let Ok((size, sessions)) = listed {
                                for i in 0..size.min(24) {
                                    if let Ok(s) = sessions.GetAt(i) {
                                        let sid = s
                                            .SourceAppUserModelId()
                                            .ok()
                                            .map(|v| v.to_string())
                                            .unwrap_or_default();
                                        seen_ids.push(sid.clone());
                                        tracked.push(subscribe_session_events(s, sid, &wake_bg));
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

                        let props_changes = MEDIA_PROPS_CHANGES.load(Ordering::Acquire);
                        let mut next = query_smtc_current(&mgr);
                        let gap_left = track_gap_left(&last, &next, &mut gap_since, Instant::now());
                        if gap_left.is_some() {
                            next = last.clone();
                        } else if let Some(track) = next.as_mut() {
                            let now = (track.source_app.clone(), props_changes);
                            if cover_read.as_ref() != Some(&now) {
                                cover_id = read_cover_id(&mgr, &track.source_app);
                                cover_read = Some(now);
                            }
                            track.cover_id = cover_id;
                        }

                        // The newest position is always kept; the UI is woken only for
                        // what it cannot work out by itself.
                        // The Island shows a switch only while there is another player.
                        let sources = media_source_ids();
                        let wake_ui = position_jumped(&last, &next)
                            || track_metadata_changed(&last, &next)
                            || sources != last_sources;
                        last_sources = sources;
                        let track_changed = match (&last, &next) {
                            (Some(a), Some(b)) => a.title != b.title || a.artist != b.artist,
                            (None, Some(_)) => true,
                            _ => false,
                        };
                        // `last` is what the UI was told: small drift then adds up to a
                        // jump instead of being forgotten every turn.
                        if wake_ui || last.as_ref().is_some_and(|l| l.position_sample.is_none()) {
                            last = next.clone();
                        }
                        // In a gap the track there is newer than `last`.
                        if gap_left.is_none() {
                            if let Ok(mut guard) = cur_bg.lock() {
                                *guard = next;
                            }
                        }
                        if wake_ui && notify_hwnd != 0 {
                            unsafe {
                                let _ = PostMessageW(
                                    HWND(notify_hwnd as *mut _),
                                    notify_msg,
                                    WPARAM(if track_changed { 1 } else { 0 }),
                                    LPARAM(0),
                                );
                            }
                        }

                        let fully_event_driven = events_cover_everything(
                            mgr_events_ok,
                            sessions_listed,
                            tracked.iter().map(TrackedSessionSub::events),
                        );

                        let Ok(guard) = wake_bg.0.lock() else {
                            break;
                        };
                        if guard.stopped {
                            break;
                        }
                        if guard.dirty {
                            continue;
                        }
                        if let Some(left) = gap_left {
                            // Another look when the gap is over, or sooner if a player calls.
                            drop(
                                wake_bg
                                    .1
                                    .wait_timeout_while(guard, left, |st| !st.stopped && !st.dirty),
                            );
                        } else if fully_event_driven {
                            drop(wake_bg.1.wait_while(guard, |st| !st.stopped && !st.dirty));
                        } else {
                            let waited = wake_bg.1.wait_timeout_while(
                                guard,
                                Duration::from_millis(3000),
                                |st| !st.stopped && !st.dirty,
                            );
                            // Nothing came: try to subscribe once more.
                            if let Ok((mut st, timeout)) = waited {
                                st.sessions_dirty |= timeout.timed_out();
                            }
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
        .map_err(|e| {
            glass_core::logging::log_msg(
                glass_core::LogLevel::Warn,
                "media",
                &format!("SMTC monitor worker could not start: {e}"),
            );
            e
        })
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suspend_and_resume_are_idempotent() {
        let svc = MediaSessionService::start(0, 0);
        svc.suspend();
        svc.suspend();
        assert!(svc.current().is_none());
        assert!(svc.handle.lock().unwrap().is_none());
        svc.resume();
        svc.resume();
        svc.suspend();
        assert!(svc.handle.lock().unwrap().is_none());
    }

    #[test]
    fn quick_skips_end_with_the_cover_of_the_last_track() {
        let request = CoverRequest::new();
        assert!(request.begin("one"));
        assert!(!request.begin("one"), "it is being read already");
        assert!(request.begin("two"));
        assert!(!request.finish("one"), "the older answer is dropped");
        assert!(request.finish("two"));
        assert!(request.begin("two"), "it can be read again later");
        request.cancel();
        assert!(!request.finish("two"));
    }

    #[test]
    fn a_cover_that_comes_after_its_title_is_a_change() {
        let track = |cover: &[u8]| {
            Some(MediaTrackInfo {
                title: "Song".into(),
                cover_id: cover_id_of(cover),
                ..Default::default()
            })
        };
        let (old, new) = (track(b"old"), track(b"new"));
        assert!(track_metadata_changed(&old, &new));
        assert!(!track_metadata_changed(&new, &track(b"new")));
        let (Some(old), Some(new)) = (old, new) else {
            unreachable!()
        };
        assert!(old.is_same_track(&new) && old.cover_key() != new.cover_key());
    }

    #[test]
    fn the_last_track_is_kept_only_over_a_short_gap() {
        let song = Some(MediaTrackInfo {
            title: "Song".into(),
            ..Default::default()
        });
        let untitled = Some(MediaTrackInfo::default());
        let now = Instant::now();
        let mut since = None;
        assert_eq!(
            track_gap_left(&song, &None, &mut since, now),
            Some(TRACK_GAP)
        );
        let later = now + TRACK_GAP / 2;
        let left = track_gap_left(&song, &untitled, &mut since, later);
        assert_eq!(left, Some(TRACK_GAP / 2), "the gap does not start anew");
        assert_eq!(
            track_gap_left(&song, &None, &mut since, now + TRACK_GAP),
            None
        );
        // The next song ends the gap, and without a last track there is nothing to keep.
        assert_eq!(track_gap_left(&song, &song, &mut since, later), None);
        assert!(since.is_none());
        assert_eq!(track_gap_left(&None, &None, &mut since, now), None);
    }

    #[test]
    fn one_missing_event_keeps_the_fallback_check() {
        let all = [true; 3];
        assert!(events_cover_everything(true, true, [all, all]));
        assert!(
            events_cover_everything(true, true, []),
            "no players, no polling"
        );
        assert!(!events_cover_everything(false, true, [all]));
        assert!(!events_cover_everything(true, false, []), "list not read");
        for missing in 0..3 {
            let mut one = all;
            one[missing] = false;
            assert!(!events_cover_everything(true, true, [all, one]));
        }
    }

    #[test]
    fn players_that_ask_together_share_one_query() {
        use std::sync::Barrier;
        let shared = SharedQuery::new();
        let runs = AtomicUsize::new(0);
        let together = Barrier::new(4);
        thread::scope(|s| {
            for _ in 0..4 {
                s.spawn(|| {
                    together.wait();
                    shared.get(|| {
                        thread::sleep(Duration::from_millis(100));
                        runs.fetch_add(1, Ordering::Relaxed)
                    })
                });
            }
        });
        // The first query, and one more for those who asked after it began.
        assert!(runs.load(Ordering::Relaxed) <= 2);
        assert!(
            shared.last.lock().unwrap().is_none(),
            "no picture stays in memory"
        );
        // A later call gets a new answer.
        assert_eq!(shared.get(|| 77), 77);
    }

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
    fn a_command_never_moves_to_another_player() {
        let list = |items: &[(&str, bool)]| -> Vec<(String, bool)> {
            items.iter().map(|(id, p)| (id.to_string(), *p)).collect()
        };
        // Spotify was closed while the browser plays.
        assert_eq!(
            pick_session(&list(&[("MSEdge", true)]), "Spotify.exe"),
            None
        );
        for cmd in [MediaControlCmd::Play, MediaControlCmd::Pause] {
            assert!(!should_fallback_to_global_media_key(cmd, false, false));
        }
        let both = list(&[("MSEdge", true), ("Spotify.exe", false)]);
        assert_eq!(pick_session(&both, "Spotify.exe"), Some(1));
        let twice = list(&[("Spotify.exe", false), ("Spotify.exe", true)]);
        assert_eq!(
            pick_session(&twice, "Spotify.exe"),
            Some(1),
            "playing first"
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

    #[test]
    fn only_a_seek_counts_as_a_position_jump() {
        let t0 = Instant::now();
        let at = |ms: u32, secs: u64, is_playing: bool| {
            Some(MediaTrackInfo {
                position_sample: Some((ms, t0 + Duration::from_secs(secs))),
                is_playing,
                ..Default::default()
            })
        };
        assert!(!position_jumped(&at(10_000, 0, true), &at(14_100, 4, true)));
        assert!(position_jumped(&at(10_000, 0, true), &at(60_000, 4, true)));
        assert!(position_jumped(&at(60_000, 0, true), &at(5_000, 1, true)));
        assert!(!position_jumped(
            &at(10_000, 0, false),
            &at(10_000, 30, false)
        ));
    }

    #[test]
    fn media_live_duration_capabilities_and_aumid_hardening() {
        assert_eq!(format_media_duration(0), "0:00");
        assert_eq!(format_media_duration(65), "1:05");
        assert_eq!(format_media_duration(3600), "1:00:00");
        assert_eq!(format_media_duration(4503), "1:15:03");

        assert_eq!(
            classify_live_stream_and_duration(0, 0, 0, 0, 0, true, 50_000_000, 100),
            (0, 0, true)
        );
        assert_eq!(
            classify_live_stream_and_duration(100, 500, 500, 0, 0, false, 0, 100),
            (0, 0, true)
        );
        assert_eq!(
            classify_live_stream_and_duration(
                20 * 10_000_000,
                10 * 10_000_000,
                130 * 10_000_000,
                10 * 10_000_000,
                130 * 10_000_000,
                true,
                10 * 10_000_000,
                150
            ),
            (25_000, 120, false)
        );

        let toggle = MediaControlCmd::TogglePlayPause;
        assert!(!should_fallback_to_global_media_key(toggle, true, false));
        assert!(should_fallback_to_global_media_key(toggle, false, false));
        assert!(!should_fallback_to_global_media_key(toggle, false, true));
        assert!(validate_thumbnail_dimensions(128, 128));
        assert!(!validate_thumbnail_dimensions(1, 1));
        assert!(!validate_thumbnail_dimensions(8192, 8192));

        assert!(find_media_app_by_source("knowledge.exe").is_none());
        assert!(find_media_app_by_source("mybrowser.exe").is_none());
        assert!(find_media_app_by_source("perplexity.exe").is_none());
        assert_eq!(
            find_media_app_by_source("potplayer64.exe").map(|p| p.id),
            Some("potplayer")
        );
        assert_eq!(
            find_media_app_by_source("discordptb.exe").map(|p| p.id),
            Some("discord")
        );
        let custom = MediaTrackInfo {
            source_app: "C:\\Tools\\MyPlayer_8wekyb3d8bbwe!App".into(),
            ..Default::default()
        };
        assert_eq!(custom.pretty_source_app(), "MyPlayer");
        let packaged = MediaTrackInfo {
            source_app: "ContosoServices.NicePlayer_8wekyb3d8bbwe!App".into(),
            ..Default::default()
        };
        assert_eq!(packaged.pretty_source_app(), "NicePlayer");
        assert!(
            rank_media_session_priority(true, false) < rank_media_session_priority(false, true)
        );
    }

    #[test]
    fn the_picked_player_wins_until_another_one_starts_while_it_is_paused() {
        let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // Paused pick, the music that was on keeps playing: the pick holds.
        assert!(pick_survives("spotify", &ids(&["edge"]), &ids(&["edge"])));
        // Something new starts while the pick is paused: follow it.
        assert!(!pick_survives("spotify", &ids(&[]), &ids(&["edge"])));
        // The pick itself plays: nothing takes over.
        assert!(pick_survives(
            "Spotify",
            &ids(&[]),
            &ids(&["spotify", "edge"])
        ));
        assert_eq!(picked_rank(3, "Spotify", Some("spotify")), 0);
        assert!(picked_rank(0, "edge", Some("spotify")) > 0);
    }
}
