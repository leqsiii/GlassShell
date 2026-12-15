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
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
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

impl MediaTrackInfo {
    pub fn has_track(&self) -> bool {
        !self.title.trim().is_empty()
    }

    pub fn pretty_source_app(&self) -> String {
        let lower = self.source_app.to_ascii_lowercase();
        if lower.contains("spotify") {
            "Spotify".into()
        } else if lower.contains("chrome") {
            "Google Chrome".into()
        } else if lower.contains("msedge") || lower.contains("edge") {
            "Microsoft Edge".into()
        } else if lower.contains("firefox") {
            "Firefox".into()
        } else if lower.contains("brave") {
            "Brave".into()
        } else if lower.contains("opera") {
            "Opera".into()
        } else if lower.contains("vivaldi") {
            "Vivaldi".into()
        } else if lower.contains("yandex") {
            "Яндекс Музыка".into()
        } else if lower.contains("vlc") {
            "VLC".into()
        } else if lower.contains("telegram") {
            "Telegram".into()
        } else if lower.contains("discord") {
            "Discord".into()
        } else if lower.contains("apple") || lower.contains("itunes") {
            "Apple Music".into()
        } else if !self.source_app.is_empty() {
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
    let is_browser_stem = |stem: &str| {
        matches!(
            stem,
            "msedge"
                | "chrome"
                | "firefox"
                | "brave"
                | "opera"
                | "vivaldi"
                | "arc"
                | "zen"
                | "yandex"
                | "browser"
        )
    };
    const MEDIA_HINTS: &[&str] = &[
        "youtube",
        "twitch",
        "kick",
        "spotify",
        "soundcloud",
        "netflix",
        "vimeo",
        "vk video",
        "вк видео",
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
        let exe_matches = src_l.contains(&stem)
            || (src_l.contains("edge") && stem == "msedge")
            || (src_l.contains("firefox") && stem == "firefox")
            || (src_l.contains("chrome") && stem == "chrome")
            || (src_l.contains("yandex") && (stem == "yandex" || stem == "browser"));
        if !exe_matches {
            continue;
        }
        let tl = w.title.trim().to_lowercase();
        if tl.is_empty() {
            continue;
        }
        let mut sc = 10i32;
        if is_browser_stem(&stem) && MEDIA_HINTS.iter().any(|kw| tl.contains(kw)) {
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

    let props = session.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
    let mut title = props
        .Title()
        .ok()
        .map(|s| s.to_string())
        .unwrap_or_default();
    let artist = props
        .Artist()
        .ok()
        .map(|s| s.to_string())
        .unwrap_or_default();
    let album = props
        .AlbumTitle()
        .ok()
        .map(|s| s.to_string())
        .unwrap_or_default();
    let source_app = session
        .SourceAppUserModelId()
        .ok()
        .map(|s| s.to_string())
        .unwrap_or_default();

    if title.trim().is_empty() {
        if !album.trim().is_empty() {
            title = album.clone();
        } else if !artist.trim().is_empty() {
            title = artist.clone();
        } else if is_playing {
            let wins = enumerate_app_windows();
            if let Some(w) = resolve_media_fallback_window(&source_app, &wins) {
                title = w.title.clone();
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
                        let delta = now_100ns - last_upd.UniversalTime;
                        if delta > 0 && delta < 12 * 3600 * 10_000_000 {
                            pos_100ns = (pos_100ns + delta).min(end_100ns);
                        }
                    }
                }
            }
            (
                (pos_100ns / 10_000_000) as u32,
                (end_100ns / 10_000_000) as u32,
            )
        })
        .unwrap_or((0, 0));

    let thumbnail = if include_thumbnail {
        let max_px = MEDIA_ARTWORK_MAX_PX.load(Ordering::Relaxed);
        props
            .Thumbnail()
            .ok()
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
    if let Ok(sessions) = manager.GetSessions() {
        let count = sessions.Size().unwrap_or(0).min(24);
        for i in 0..count {
            if let Ok(sess) = sessions.GetAt(i) {
                if let Some(item) = extract_session_info(&sess, false) {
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
            let rank = rank_media_session_priority(item.info.is_playing, true);
            if best.as_ref().map(|(r, _)| rank < *r).unwrap_or(true) {
                best = Some((rank, item.info));
            }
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

        // Fallback: surface active unmuted audio streams (e.g. YouTube in a browser whose SMTC
        // session was suppressed or still buffering) alongside SMTC sessions!
        let audio_sessions = crate::audio_mixer::list_app_audio_sessions();
        let mut open_wins_cache: Option<Vec<crate::windows_tracker::WindowInfo>> = None;
        for sess in audio_sessions {
            if sess.is_system_sounds || !sess.is_active || sess.muted || sess.peak <= 0.001 {
                continue;
            }
            let stem = Path::new(&sess.exe_path)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let supported = matches!(
                stem.as_str(),
                "msedge"
                    | "chrome"
                    | "firefox"
                    | "brave"
                    | "opera"
                    | "vivaldi"
                    | "arc"
                    | "zen"
                    | "yandex"
                    | "browser"
                    | "spotify"
                    | "vlc"
                    | "aimp"
                    | "foobar2000"
                    | "mpv"
                    | "musicbee"
                    | "applemusic"
                    | "yandexmusic"
                    | "potplayermini64"
                    | "potplayermini"
                    | "telegram"
            );
            if !supported {
                continue;
            }
            let already = out.iter().any(|item| {
                crate::audio_mixer::find_audio_session_for_media_source(
                    &item.info.source_app,
                    std::slice::from_ref(&sess),
                )
                .is_some()
            });
            if already {
                continue;
            }
            let wins = open_wins_cache.get_or_insert_with(enumerate_app_windows);
            if let Some(w) = resolve_media_fallback_window(&stem, wins) {
                let exe_file = Path::new(&sess.exe_path)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(&stem)
                    .to_string();
                out.push(MediaSessionItem {
                    info: MediaTrackInfo {
                        title: w.title.trim().to_string(),
                        artist: String::new(),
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
/// (used by Sound Flyout & Control Center for instant load).
pub fn query_primary_media_with_artwork() -> Option<MediaSessionItem> {
    run_media_mta(|| {
        let mut out = None;
        if let Some(mgr) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
            .ok()
            .and_then(|op| op.get().ok())
        {
            if let Ok(cur) = mgr.GetCurrentSession() {
                out = extract_session_info(&cur, true);
            }
            if out.is_none() {
                if let Ok(sessions) = mgr.GetSessions() {
                    let count = sessions.Size().unwrap_or(0).min(8);
                    for i in 0..count {
                        if let Ok(sess) = sessions.GetAt(i) {
                            if let Some(item) = extract_session_info(&sess, true) {
                                out = Some(item);
                                break;
                            }
                        }
                    }
                }
            }
        }
        out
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
                    if sid.eq_ignore_ascii_case(target) {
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
    let worker = MEDIA_SEEK_WORKER.get_or_init(|| {
        let mut com_inited = false;
        let mut com_guard: Option<ComApartmentGuard> = None;
        let mut cached_mgr: Option<GlobalSystemMediaTransportControlsSessionManager> = None;
        glass_core::LatestValueWorker::spawn(
            "glass-media-seek",
            move |(target, pos): (String, u32)| {
                if !com_inited {
                    com_inited = true;
                    com_guard = ComApartmentGuard::init_mta().ok();
                }
                if com_guard.is_none() {
                    return;
                }
                if cached_mgr.is_none() {
                    cached_mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                        .ok()
                        .and_then(|op| op.get().ok());
                }
                if let Some(ref mgr) = cached_mgr {
                    if !execute_seek_with_manager(mgr, &target, pos) {
                        // Refresh manager once on failure (e.g., media service restart).
                        cached_mgr =
                            GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                                .ok()
                                .and_then(|op| op.get().ok());
                        if let Some(ref fresh_mgr) = cached_mgr {
                            let _ = execute_seek_with_manager(fresh_mgr, &target, pos);
                        }
                    }
                }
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
                            if sid.eq_ignore_ascii_case(&target) {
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

    // 1. Direct executable stem match (e.g., "msedge" in "msedge.exe", "spotify" in "Spotify.exe")
    let exe_match = if !stem.is_empty() && !src_l.is_empty() {
        src_l.contains(&stem)
            || (src_l.contains("edge") && stem == "msedge")
            || (src_l.contains("chrome") && stem == "chrome")
            || (src_l.contains("firefox") && stem == "firefox")
            || (src_l.contains("brave") && stem == "brave")
            || (src_l.contains("opera") && stem == "opera")
            || (src_l.contains("vivaldi") && stem == "vivaldi")
            || (src_l.contains("spotify") && stem == "spotify")
            || (src_l.contains("telegram") && stem == "telegram")
            || (src_l.contains("discord") && stem == "discord")
            || (src_l.contains("vlc") && stem == "vlc")
            || (src_l.contains("yandex") && stem.contains("yandex"))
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
}

fn signal_media_wake(pair: &Arc<(Mutex<MediaWakeState>, Condvar)>) {
    if let Ok(mut st) = pair.0.lock() {
        st.dirty = true;
        pair.1.notify_one();
    }
}

struct TrackedSessionSub {
    source_id: String,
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
            signal_media_wake(&w1);
            Ok(())
        }))
        .ok();
    let w2 = Arc::clone(wake_pair);
    let playback_token = session
        .PlaybackInfoChanged(&TypedEventHandler::<
            GlobalSystemMediaTransportControlsSession,
            PlaybackInfoChangedEventArgs,
        >::new(move |_, _| {
            signal_media_wake(&w2);
            Ok(())
        }))
        .ok();
    TrackedSessionSub {
        source_id,
        session,
        props_token,
        playback_token,
    }
}

/// Event-driven background worker monitoring Windows System Media Transport Controls (SMTC).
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
                                    signal_media_wake(&w_cur);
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
                                signal_media_wake(&w_sess);
                                Ok(())
                            }))
                            .ok();
                        let mgr_events_ok = cur_tok.is_some() && sess_tok.is_some();

                        let mut tracked: Option<TrackedSessionSub> = None;
                        let mut last: Option<MediaTrackInfo> = None;

                        loop {
                            {
                                let Ok(mut st) = wake_bg.0.lock() else {
                                    break;
                                };
                                if st.stopped {
                                    break;
                                }
                                st.dirty = false;
                            }

                            let next = query_smtc_current(&mgr);

                            // Keep session-level push event subscriptions attached to the active session.
                            let desired_id = next
                                .as_ref()
                                .map(|t| t.source_app.clone())
                                .unwrap_or_default();
                            let need_resub = match (&tracked, desired_id.is_empty()) {
                                (None, true) => false,
                                (Some(sub), false) => {
                                    !sub.source_id.eq_ignore_ascii_case(&desired_id)
                                }
                                _ => true,
                            };
                            if need_resub {
                                if let Some(old) = tracked.take() {
                                    old.unsubscribe();
                                }
                                if !desired_id.is_empty() {
                                    let mut found = None;
                                    if let Ok(sessions) = mgr.GetSessions() {
                                        let count = sessions.Size().unwrap_or(0).min(24);
                                        for i in 0..count {
                                            if let Ok(s) = sessions.GetAt(i) {
                                                let sid = s
                                                    .SourceAppUserModelId()
                                                    .ok()
                                                    .map(|v| v.to_string())
                                                    .unwrap_or_default();
                                                if sid.eq_ignore_ascii_case(&desired_id) {
                                                    found = Some((s, sid));
                                                    break;
                                                }
                                            }
                                        }
                                    }
                                    if found.is_none() {
                                        if let Ok(cs) = mgr.GetCurrentSession() {
                                            let sid = cs
                                                .SourceAppUserModelId()
                                                .ok()
                                                .map(|v| v.to_string())
                                                .unwrap_or_default();
                                            found = Some((cs, sid));
                                        }
                                    }
                                    if let Some((sess, sid)) = found {
                                        tracked =
                                            Some(subscribe_session_events(sess, sid, &wake_bg));
                                    }
                                }
                            }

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
                                .as_ref()
                                .map(|s| s.props_token.is_some() && s.playback_token.is_some())
                                .unwrap_or(true);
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

                        if let Some(old) = tracked.take() {
                            old.unsubscribe();
                        }
                        if let Some(tok) = cur_tok {
                            let _ = mgr.RemoveCurrentSessionChanged(tok);
                        }
                        if let Some(tok) = sess_tok {
                            let _ = mgr.RemoveSessionsChanged(tok);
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
}
