//! Lyrics of the playing track from lrclib.net, and from lrcmux.dev when it has none.
//!
//! Off by default: the title and the artist leave the PC. Only music players are asked about, never
//! a browser or a video player, whose titles can name anything the user watches. Nothing is
//! written to disk and no title goes to the log.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use glass_core::logging::log_msg;
use glass_core::lyrics::{
    best_search_lyrics, has_word_times, lyricsfile_for, synced_lyrics_of, LyricLine,
};
use glass_core::LogLevel;

use crate::media_session::{find_media_app_by_source, MediaAppKind};
use crate::weather::{http_status_error, winhttp_get_capped};

const HOST: &str = "lrclib.net";
/// Asked only when [`HOST`] gave no lyrics.
const BACKUP_HOST: &str = "api.lrcmux.dev";
/// Songs kept in memory, so going back to one does not ask again.
const CACHE_SONGS: usize = 8;
/// Songs asked about at the same time: a slow answer for a skipped one does not hold the next.
const MAX_REQUESTS: usize = 3;
/// After a failed request (no network, a server error) the song is asked about again.
const RETRY_AFTER: Duration = Duration::from_secs(30);
/// How soon a surface looks for the answer it waits for.
const LOOK_AGAIN_MS: u32 = 300;
/// A search answer holds up to twenty versions of a song with their word times.
const SEARCH_MAX_BYTES: usize = 2 * 1024 * 1024;
const EXACT_MAX_BYTES: usize = 256 * 1024;

type Lines = Arc<Vec<LyricLine>>;

/// What is known about the lyrics of a track.
#[derive(Debug, Clone)]
pub enum LyricsState {
    /// Not a music player, or too little is known about the track: nothing is asked.
    NotAsked,
    Searching,
    NotFound,
    /// The request failed; it is worth asking again after this time.
    Unavailable {
        retry_ms: u32,
    },
    Found(Lines),
}

impl LyricsState {
    /// The text that stands where the words would be, while there are none.
    pub fn message_key(&self) -> Option<&'static str> {
        match self {
            Self::Found(_) => None,
            Self::Searching => Some("lyrics.searching"),
            Self::NotFound => Some("lyrics.none"),
            Self::Unavailable { .. } => Some("lyrics.offline"),
            Self::NotAsked => Some("lyrics.players_only"),
        }
    }

    /// When to look again although the song does not move: nothing else repaints a paused player.
    pub fn look_again_ms(&self) -> Option<u32> {
        match self {
            Self::Searching => Some(LOOK_AGAIN_MS),
            Self::Unavailable { retry_ms } => Some((*retry_ms).max(LOOK_AGAIN_MS)),
            _ => None,
        }
    }
}

enum Answer {
    /// An empty list means "asked, none found".
    Lines(Lines),
    Failed {
        at: Instant,
    },
}

struct Cache {
    /// Newest last.
    songs: Vec<(String, Answer)>,
    in_flight: Vec<String>,
}

impl Cache {
    const fn new() -> Self {
        Self {
            songs: Vec::new(),
            in_flight: Vec::new(),
        }
    }

    /// What is known about `key`, and whether the caller has to ask for it now.
    fn look_up(&mut self, key: &str, now: Instant) -> (LyricsState, bool) {
        if let Some(i) = self.songs.iter().position(|(k, _)| k == key) {
            match &self.songs[i].1 {
                Answer::Lines(lines) if lines.is_empty() => return (LyricsState::NotFound, false),
                Answer::Lines(lines) => return (LyricsState::Found(Arc::clone(lines)), false),
                Answer::Failed { at } => {
                    let left = RETRY_AFTER.saturating_sub(now.saturating_duration_since(*at));
                    if !left.is_zero() {
                        let retry_ms = u32::try_from(left.as_millis()).unwrap_or(u32::MAX);
                        return (LyricsState::Unavailable { retry_ms }, false);
                    }
                    self.songs.remove(i);
                }
            }
        }
        let ask = self.in_flight.len() < MAX_REQUESTS && !self.in_flight.iter().any(|k| k == key);
        if ask {
            self.in_flight.push(key.to_string());
        }
        (LyricsState::Searching, ask)
    }

    fn store(&mut self, key: String, found: Result<Vec<LyricLine>, String>, now: Instant) {
        self.in_flight.retain(|k| *k != key);
        self.songs.retain(|(k, _)| *k != key);
        if self.songs.len() >= CACHE_SONGS {
            self.songs.remove(0);
        }
        let answer = match found {
            Ok(lines) => Answer::Lines(Arc::new(lines)),
            Err(_) => Answer::Failed { at: now },
        };
        self.songs.push((key, answer));
    }
}

static CACHE: Mutex<Cache> = Mutex::new(Cache::new());

fn cache() -> std::sync::MutexGuard<'static, Cache> {
    CACHE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The lyrics of [`HOST`], or of [`BACKUP_HOST`] when there are none. A song unknown to the first is
/// settled by the second, even when that one does not answer: it is an extra, not a requirement.
fn fetch(
    artist: &str,
    title: &str,
    duration_secs: u32,
    get: impl Fn(&str, &str, usize) -> Result<String, String>,
) -> Result<Vec<LyricLine>, String> {
    let first = fetch_main(artist, title, duration_secs, |path, max| {
        get(HOST, path, max)
    });
    if first.as_ref().is_ok_and(|lines| !lines.is_empty()) {
        return first;
    }
    let path = format!(
        "/get?title={}&artist={}&duration={duration_secs}&format=lyricsfile",
        glass_core::meta::url_encode_query_value(title),
        glass_core::meta::url_encode_query_value(artist)
    );
    match get(BACKUP_HOST, &path, EXACT_MAX_BYTES) {
        Ok(body) => {
            let lines = lyricsfile_for(&body, duration_secs);
            if !lines.is_empty() {
                return Ok(lines);
            }
        }
        Err(e) if e == http_status_error(404) => {}
        Err(e) => log_msg(
            LogLevel::Debug,
            "lyrics",
            &format!("backup lookup failed: {e}"),
        ),
    }
    first
}

/// The exact entry of the song; when it has no word times, another version of it that does.
/// `Ok` with no lines is a real "none"; an error means the server could not be asked.
fn fetch_main(
    artist: &str,
    title: &str,
    duration_secs: u32,
    get: impl Fn(&str, usize) -> Result<String, String>,
) -> Result<Vec<LyricLine>, String> {
    let query = format!(
        "track_name={}&artist_name={}",
        glass_core::meta::url_encode_query_value(title),
        glass_core::meta::url_encode_query_value(artist)
    );
    let exact = match get(
        &format!("/api/get?{query}&duration={duration_secs}"),
        EXACT_MAX_BYTES,
    ) {
        Ok(body) => synced_lyrics_of(&body),
        // The server does not know the song.
        Err(e) if e == http_status_error(404) => Ok(Vec::new()),
        // Told to slow down, offline or a server fault: a second request would fail the same way.
        Err(e) => return Err(e),
    };
    if exact.as_ref().is_ok_and(|l| has_word_times(l)) {
        return exact;
    }
    let found = get(&format!("/api/search?{query}"), SEARCH_MAX_BYTES).and_then(|body| {
        let trusted = exact.as_deref().unwrap_or_default();
        best_search_lyrics(&body, duration_secs, trusted)
    });
    match (found, exact) {
        (Ok(found), _) if has_word_times(&found) => Ok(found),
        (_, Ok(exact)) if !exact.is_empty() => Ok(exact),
        (Ok(found), _) if !found.is_empty() => Ok(found),
        (Err(e), _) | (_, Err(e)) => Err(e),
        (Ok(none), Ok(_)) => Ok(none),
    }
}

/// The synced lyrics of this track. Never blocks: the first call for a song starts a worker, and
/// a later repaint finds the answer.
pub fn lyrics_for(source_app: &str, artist: &str, title: &str, duration_secs: u32) -> LyricsState {
    let is_music = find_media_app_by_source(source_app)
        .is_some_and(|p| p.kind == MediaAppKind::DedicatedAudio);
    let (artist, title) = (artist.trim(), title.trim());
    if !is_music || artist.is_empty() || title.is_empty() || duration_secs == 0 {
        return LyricsState::NotAsked;
    }
    let key = format!("{artist}\n{title}\n{duration_secs}");
    let (state, ask) = cache().look_up(&key, Instant::now());
    if !ask {
        return state;
    }

    let (artist, title) = (artist.to_string(), title.to_string());
    let worker_key = key.clone();
    let spawned = std::thread::Builder::new()
        .name("glass-lyrics".into())
        .spawn(move || {
            // A panic must still give the request slot back.
            let found = std::panic::catch_unwind(|| {
                fetch(&artist, &title, duration_secs, winhttp_get_capped)
            })
            .unwrap_or_else(|_| Err("lyrics parser panicked".to_string()));
            if let Err(e) = &found {
                log_msg(LogLevel::Debug, "lyrics", &format!("lookup failed: {e}"));
            }
            cache().store(worker_key, found, Instant::now());
        });
    if let Err(e) = spawned {
        log_msg(LogLevel::Warn, "lyrics", &format!("thread failed: {e}"));
        cache().store(key, Err(e.to_string()), Instant::now());
    }
    state
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    const SONG: &str = r#"{"syncedLyrics": "[00:01.00] a\n[00:05.00] b"}"#;

    fn ask(exact: Result<&str, String>, search: Result<&str, String>) -> Result<usize, String> {
        fetch_main("x", "y", 100, |path, _| {
            if path.starts_with("/api/get?") {
                exact.clone().map(str::to_string)
            } else {
                search.clone().map(str::to_string)
            }
        })
        .map(|lines| lines.len())
    }

    #[test]
    fn only_an_answer_of_the_server_means_there_are_no_lyrics() {
        let timeout = || Err("No response from the server".to_string());
        assert_eq!(ask(Ok(SONG), timeout()), Ok(2));
        assert_eq!(ask(Err(http_status_error(404)), Ok("[]")), Ok(0));
        assert_eq!(ask(Ok(r#"{"syncedLyrics": null}"#), Ok("[]")), Ok(0));
        assert!(ask(timeout(), timeout()).is_err());
        assert!(ask(timeout(), Ok("[]")).is_err());
        assert!(ask(Err(http_status_error(404)), timeout()).is_err());
        assert!(ask(Err(http_status_error(503)), Ok("[]")).is_err());
    }

    #[test]
    fn the_backup_is_asked_only_when_the_first_service_has_none() {
        const FILE: &str =
            "metadata:\n    duration_ms: 100000\nlines:\n    - text: a\n      start_ms: 10\n";
        let ask = |first: Result<&str, String>, backup: Result<&str, String>| {
            let asked = RefCell::new(0);
            let found = fetch("x", "y", 100, |host, path, _| {
                if host == BACKUP_HOST {
                    *asked.borrow_mut() += 1;
                    backup.clone().map(str::to_string)
                } else if path.starts_with("/api/get?") {
                    first.clone().map(str::to_string)
                } else {
                    Ok("[]".to_string())
                }
            });
            (found.map(|l| l.len()).ok(), asked.into_inner())
        };
        let none = || Err(http_status_error(404));
        let down = || Err("No response from the server".to_string());
        assert_eq!(ask(Ok(SONG), Ok(FILE)), (Some(2), 0));
        // The line, and the silence after it is not marked: the file gives no end.
        assert_eq!(ask(none(), Ok(FILE)), (Some(1), 1));
        assert_eq!(ask(down(), Ok(FILE)), (Some(1), 1));
        assert_eq!(ask(none(), none()), (Some(0), 1));
        assert_eq!(ask(none(), down()), (Some(0), 1));
        // The first one is asked again later.
        assert_eq!(ask(down(), none()), (None, 1));
    }

    /// `PRIVACY.md` names everything that is sent: keep the two the same.
    #[test]
    fn requests_carry_the_title_the_artist_and_the_length_only() {
        let asked = RefCell::new(Vec::new());
        let _ = fetch("An Artist", "A Song", 215, |_, path, _| {
            asked.borrow_mut().push(path.to_string());
            Err(http_status_error(404))
        });
        let names: Vec<Vec<String>> = asked
            .borrow()
            .iter()
            .map(|path| {
                let query = path.split_once('?').map_or("", |(_, q)| q);
                query
                    .split('&')
                    .map(|p| p.split('=').next().unwrap_or_default().to_string())
                    .collect()
            })
            .collect();
        assert_eq!(
            names,
            [
                vec!["track_name", "artist_name", "duration"],
                vec!["track_name", "artist_name"],
                vec!["title", "artist", "duration", "format"]
            ]
        );
    }

    #[test]
    fn nothing_is_asked_without_a_music_player_and_full_details() {
        for (app, artist, title, secs) in [
            ("chrome.exe", "x", "y", 100),
            ("Spotify.exe", "", "y", 100),
            ("Spotify.exe", "x", " ", 100),
            ("Spotify.exe", "x", "y", 0),
        ] {
            let state = lyrics_for(app, artist, title, secs);
            assert!(matches!(state, LyricsState::NotAsked), "{app} {title}");
        }
    }

    #[test]
    fn a_failed_request_is_repeated_after_a_while() {
        let (mut cache, t0) = (Cache::new(), Instant::now());
        assert!(cache.look_up("a", t0).1);
        cache.store("a".into(), Err("timeout".into()), t0);
        let (state, ask) = cache.look_up("a", t0 + Duration::from_secs(10));
        assert!(!ask, "no request every time a surface looks");
        assert_eq!(state.look_again_ms(), Some(20_000));
        let (state, ask) = cache.look_up("a", t0 + RETRY_AFTER);
        assert!(ask && matches!(state, LyricsState::Searching));
        cache.store("a".into(), synced_lyrics_of(SONG), t0 + RETRY_AFTER);
        let (state, ask) = cache.look_up("a", t0 + RETRY_AFTER);
        assert!(!ask && matches!(state, LyricsState::Found(_)));
    }

    #[test]
    fn a_slow_song_does_not_hold_the_next_one() {
        let (mut cache, now) = (Cache::new(), Instant::now());
        assert!(cache.look_up("a", now).1);
        // Two surfaces that show the same song make one request.
        assert!(cache.look_up("c", now).1);
        assert!(!cache.look_up("c", now).1);
        assert!(cache.look_up("d", now).1);
        assert!(!cache.look_up("e", now).1, "requests are limited");
        cache.store("a".into(), synced_lyrics_of(SONG), now);
        assert!(cache.look_up("e", now).1);
        // The late answer for `a` is not the answer for `c`.
        assert!(matches!(cache.look_up("c", now).0, LyricsState::Searching));
        for i in 0..20 {
            cache.store(format!("s{i}"), Ok(Vec::new()), now);
        }
        assert_eq!(cache.songs.len(), CACHE_SONGS);
    }
}
