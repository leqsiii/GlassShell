//! Time-synced song lyrics: the answer of lrclib.net and what of it is on screen at a moment.
//!
//! A song comes either with a time per line (`syncedLyrics`, the LRC format) or, for many, with
//! a time per word too (`lyricsfile`, a small YAML document). lrcmux.dev, asked when lrclib.net
//! has nothing, answers with a `lyricsfile` alone.

use crate::json::{parse_json, JsonValue};

/// Longest text kept of one line, so a broken answer cannot fill the memory or the drawing.
const MAX_LINE_CHARS: usize = 200;
const MAX_LINES: usize = 1000;
const MAX_WORDS: usize = 60;
/// A silence this long after a line shows as an instrumental gap.
const GAP_MS: u32 = 4_000;
/// The longest a single word is filled for; a held note simply stays lit after it.
const MAX_WORD_MS: u32 = 2_500;
/// A version of the song this close in length has the same timing.
const DURATION_SLACK_SECS: f64 = 2.0;
/// Spotify with crossfade reports a track shorter than it is, by up to this much.
const CROSSFADE_SLACK_SECS: f64 = 15.0;
/// Two versions of a song time a line "the same" within this.
const SAME_LINE_MS: u32 = 700;
/// Text appears this much ahead of its stamp: the eye needs a moment before the ear does.
pub const LYRIC_LEAD_MS: u32 = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LyricWord {
    pub ms: u32,
    /// Where the word ends in the line, in UTF-16 units (what the text layout counts).
    pub end: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LyricLine {
    pub ms: u32,
    /// Empty for an instrumental gap.
    pub text: String,
    /// Empty when the song has a time per line only.
    pub words: Vec<LyricWord>,
    pub end_ms: Option<u32>,
}

/// The time of a `[mm:ss.xx]` stamp at the start of `line`, and what follows it.
fn lrc_stamp(line: &str) -> Option<(u32, &str)> {
    let (stamp, rest) = line.strip_prefix('[')?.split_once(']')?;
    let (minutes, seconds) = stamp.split_once(':')?;
    let minutes: u32 = minutes.parse().ok()?;
    let seconds: f64 = seconds.parse().ok()?;
    if minutes > 600 || !(0.0..60.0).contains(&seconds) {
        return None;
    }
    let ms = minutes * 60_000 + (seconds * 1000.0).round() as u32;
    Some((ms, rest.trim_start()))
}

/// Reads `[mm:ss.xx] text` lines; a line with several times is sung at each of them. Lines without
/// a time (tags like `[ar:..]`) are skipped.
pub fn parse_lrc(source: &str) -> Vec<LyricLine> {
    let mut lines: Vec<LyricLine> = source
        .lines()
        .flat_map(|line| {
            let mut rest = line.trim();
            let mut times = Vec::new();
            while let Some((ms, after)) = lrc_stamp(rest) {
                times.push(ms);
                rest = after;
            }
            let text: String = rest.chars().take(MAX_LINE_CHARS).collect();
            times.into_iter().map(move |ms| LyricLine {
                ms,
                text: text.clone(),
                ..Default::default()
            })
        })
        .take(MAX_LINES)
        .collect();
    lines.sort_by_key(|l| l.ms);
    lines
}

/// A YAML scalar on one line, as the file writes it: quoted or bare.
fn scalar(raw: &str) -> String {
    let raw = raw.trim();
    if let Some(inner) = raw.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
        return inner.replace("''", "'");
    }
    if raw.starts_with('"') {
        if let Ok(JsonValue::String(text)) = parse_json(raw) {
            return text;
        }
    }
    raw.to_string()
}

#[derive(Default)]
struct RawLine {
    ms: Option<u32>,
    end_ms: Option<u32>,
    text: String,
    words: Vec<(String, Option<u32>)>,
}

impl RawLine {
    fn build(self) -> Option<LyricLine> {
        let ms = self.ms?;
        let mut text = String::new();
        let mut words = Vec::new();
        let mut units = 0u32;
        let mut latest = 0u32;
        for (word, at) in self.words {
            let Some(at) = at else {
                continue;
            };
            if text.len() + word.len() > MAX_LINE_CHARS * 4 {
                break;
            }
            text.push_str(&word);
            units += word.encode_utf16().count() as u32;
            // The space after a word is not part of what gets filled.
            let spaces =
                (word.encode_utf16().count() - word.trim_end().encode_utf16().count()) as u32;
            // The fill searches by time: a word never starts before the one it follows.
            latest = latest.max(at);
            words.push(LyricWord {
                ms: latest,
                end: units.saturating_sub(spaces),
            });
        }
        if words.is_empty() {
            text = self.text.chars().take(MAX_LINE_CHARS).collect();
        }
        Some(LyricLine {
            ms,
            text: text.trim_end().to_string(),
            words,
            // An end before the start would add an empty line out of order.
            end_ms: self.end_ms.filter(|&end| end >= ms),
        })
    }
}

/// The `lines:` section of a `lyricsfile`. Anything it does not know is skipped.
pub fn parse_lyricsfile(source: &str) -> Vec<LyricLine> {
    let mut raw: Vec<RawLine> = Vec::new();
    let mut inside = false;
    let mut words_full = false;
    // How far the list of lines is indented: 0 at lrclib.net, 4 at lrcmux.dev.
    let mut list_indent = None;
    for row in source.lines() {
        let body = row.trim_start();
        if body.is_empty() {
            continue;
        }
        let indent = row.len() - body.len();
        if indent == 0 && !body.starts_with('-') {
            inside = body.trim_end() == "lines:";
            continue;
        }
        if !inside {
            continue;
        }
        let item = body.strip_prefix("- ");
        let indent = indent.saturating_sub(*list_indent.get_or_insert(indent));
        let Some((key, value)) = item.unwrap_or(body).split_once(':') else {
            continue;
        };
        if item.is_some() && indent == 0 {
            if raw.len() >= MAX_LINES {
                break;
            }
            raw.push(RawLine::default());
        }
        let Some(line) = raw.last_mut() else {
            continue;
        };
        // Words are the list nested in a line.
        let in_word = indent > 2 || (indent > 0 && item.is_some());
        if in_word {
            if item.is_some() {
                words_full = line.words.len() >= MAX_WORDS;
                if !words_full {
                    line.words.push((String::new(), None));
                }
            }
            // The keys of a word past the limit must not overwrite the last one kept.
            if words_full {
                continue;
            }
            let Some(word) = line.words.last_mut() else {
                continue;
            };
            match key {
                "text" => word.0 = scalar(value),
                "start_ms" => word.1 = value.trim().parse().ok(),
                _ => {}
            }
        } else {
            match key {
                "text" => line.text = scalar(value),
                "start_ms" => line.ms = value.trim().parse().ok(),
                "end_ms" => line.end_ms = value.trim().parse().ok(),
                _ => {}
            }
        }
    }
    let mut built: Vec<LyricLine> = raw.into_iter().filter_map(RawLine::build).collect();
    built.sort_by_key(|l| l.ms);
    let mut lines = Vec::with_capacity(built.len());
    let mut rest = built.into_iter().peekable();
    while let Some(line) = rest.next() {
        let gap = line.end_ms.filter(|&end| {
            rest.peek()
                .is_none_or(|next| next.ms.saturating_sub(end) >= GAP_MS)
        });
        lines.push(line);
        if let Some(end) = gap {
            lines.push(LyricLine {
                ms: end,
                ..Default::default()
            });
        }
    }
    lines
}

fn lyrics_of(entry: &JsonValue) -> Vec<LyricLine> {
    let field = |name| entry.get(name).and_then(|v: &JsonValue| v.as_str());
    let words = field("lyricsfile")
        .map(parse_lyricsfile)
        .unwrap_or_default();
    if has_word_times(&words) {
        return words;
    }
    field("syncedLyrics").map(parse_lrc).unwrap_or_default()
}

pub fn has_word_times(lines: &[LyricLine]) -> bool {
    lines.iter().any(|l| !l.words.is_empty())
}

/// The lyrics of one `/api/get` answer; empty when the song has only plain text or none.
pub fn synced_lyrics_of(json: &str) -> Result<Vec<LyricLine>, String> {
    Ok(lyrics_of(&parse_json(json)?))
}

/// The lyrics of a bare `lyricsfile` when it is of a song this long. The server also answers with
/// another version of the song, whose lines come at other times.
pub fn lyricsfile_for(source: &str, duration_secs: u32) -> Vec<LyricLine> {
    let length = source
        .lines()
        .take_while(|row| row.trim_end() != "lines:")
        .find_map(|row| row.trim().strip_prefix("duration_ms:"))
        .and_then(|ms| ms.trim().parse::<f64>().ok());
    let fits = length
        .is_some_and(|ms| (ms / 1000.0 - f64::from(duration_secs)).abs() <= DURATION_SLACK_SECS);
    if fits {
        parse_lyricsfile(source)
    } else {
        Vec::new()
    }
}

/// Whether `other` times the same recording as `trusted`: nearly every line starts with it.
fn same_timing(trusted: &[LyricLine], other: &[LyricLine]) -> bool {
    let starts: Vec<u32> = other
        .iter()
        .filter(|l| !l.text.is_empty())
        .map(|l| l.ms)
        .collect();
    let (mut lines, mut near) = (0, 0);
    for line in trusted.iter().filter(|l| !l.text.is_empty()) {
        lines += 1;
        near += usize::from(starts.iter().any(|ms| ms.abs_diff(line.ms) <= SAME_LINE_MS));
    }
    lines >= 4 && near * 5 >= lines * 4
}

/// The best entry of an `/api/search` answer for a song this long: one with word times if there
/// is one, then the closest in length. What an entry says it has does not count, only its lines do.
pub fn best_search_lyrics(
    json: &str,
    duration_secs: u32,
    trusted: &[LyricLine],
) -> Result<Vec<LyricLine>, String> {
    let root = parse_json(json)?;
    let entries = root.as_array().ok_or("search answer is not a list")?;
    let best = entries
        .iter()
        .filter_map(|e| {
            let length = e.get("duration")?.as_f64()?;
            let off = (length - f64::from(duration_secs)).abs();
            // A longer version is taken for its word times only, and only when its lines start
            // where those of the version that matches the length do.
            let longer = length > f64::from(duration_secs) && off <= CROSSFADE_SLACK_SECS;
            let near = off <= DURATION_SLACK_SECS;
            if !near && !longer {
                return None;
            }
            let lines = lyrics_of(e);
            let words = has_word_times(&lines);
            let fits = !lines.is_empty() && (near || (words && same_timing(trusted, &lines)));
            fits.then_some((!words, off, lines))
        })
        .min_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    Ok(best.map(|(_, _, lines)| lines).unwrap_or_default())
}

/// The line that sounds at `ms`; `None` before the first one.
pub fn line_at(lines: &[LyricLine], ms: u32) -> Option<usize> {
    lines.partition_point(|l| l.ms <= ms).checked_sub(1)
}

/// The word being sung in the current line, in UTF-16 units of its text.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SungWord {
    pub from: u32,
    pub to: u32,
    /// How much of `from..to` is filled, 0 to 1.
    pub progress: f32,
}

/// What the lyrics show at one moment of the song.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LyricFrame {
    /// The line that sounds; `None` before the first one.
    pub line: Option<usize>,
    /// 0 as the line changes, 1 once the new one has settled.
    pub settle: f32,
    /// `None` when the line has no word times and lights as a whole.
    pub word: Option<SungWord>,
    /// Song time until the picture changes again (0 while it moves); `None` when it never will.
    pub next_change_ms: Option<u32>,
}

/// The sung word of a line with word times, and the song time until the fill moves again.
fn sung_word(line: &LyricLine, next_line_ms: Option<u32>, at: u32) -> (SungWord, Option<u32>) {
    let words = &line.words;
    let started = words.partition_point(|w| w.ms <= at);
    let next_word_ms = words.get(started).map(|w| w.ms);
    let Some(sung) = started.checked_sub(1).map(|i| &words[i]) else {
        let none = SungWord {
            from: 0,
            to: 0,
            progress: 0.0,
        };
        return (none, next_word_ms.map(|ms| ms - at));
    };
    let until = next_word_ms
        .or(line.end_ms)
        .or(next_line_ms)
        .unwrap_or(sung.ms.saturating_add(MAX_WORD_MS));
    let span = until.saturating_sub(sung.ms).clamp(1, MAX_WORD_MS);
    let progress = ((at - sung.ms) as f32 / span as f32).min(1.0);
    let word = SungWord {
        from: started.checked_sub(2).map_or(0, |i| words[i].end),
        to: sung.end,
        progress,
    };
    let next = if progress < 1.0 {
        Some(0)
    } else {
        next_word_ms
            .or(next_line_ms)
            .map(|ms| ms.saturating_sub(at))
    };
    (word, next)
}

/// A pure function of the position, so a seek or a late frame lands in the right place.
/// Without `words` every line lights as a whole, so nothing moves between two lines.
pub fn lyric_frame(lines: &[LyricLine], position_ms: i64, swap_ms: f32, words: bool) -> LyricFrame {
    let led = position_ms.saturating_add(i64::from(LYRIC_LEAD_MS));
    // A minus shift puts the song time before the start: nothing is due until the first line.
    if led < 0 {
        return LyricFrame {
            line: None,
            settle: 1.0,
            word: None,
            next_change_ms: lines
                .first()
                .map(|l| u32::try_from(i64::from(l.ms) - led).unwrap_or(u32::MAX)),
        };
    }
    let at = u32::try_from(led).unwrap_or(u32::MAX);
    let line = line_at(lines, at);
    let settle = line.map_or(1.0, |i| {
        ((at - lines[i].ms) as f32 / swap_ms.max(1.0)).min(1.0)
    });
    let next_line_ms = lines.get(line.map_or(0, |i| i + 1)).map(|l| l.ms);
    let mut next_change = next_line_ms.map(|ms| ms - at);
    let mut word = None;
    if let Some(current) = line
        .map(|i| &lines[i])
        .filter(|l| words && !l.words.is_empty())
    {
        let (sung, next) = sung_word(current, next_line_ms, at);
        word = Some(sung);
        next_change = next;
    }
    LyricFrame {
        line,
        settle,
        word,
        next_change_ms: if settle < 1.0 { Some(0) } else { next_change },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_entry_that_only_claims_lyrics_is_passed_over() {
        let json = r#"[{"duration":100,"hasWordSync":true},
            {"duration":100,"syncedLyrics":"no times here"},
            {"duration":101,"syncedLyrics":"[00:01.00] ok"}]"#;
        let lines = best_search_lyrics(json, 100, &[]).unwrap();
        assert_eq!(lines.len(), 1);
        assert_eq!((lines[0].ms, lines[0].text.as_str()), (1000, "ok"));
    }

    #[test]
    fn a_repeated_lrc_line_is_shown_at_each_of_its_times() {
        let of = |s: &str| -> Vec<(u32, String)> {
            parse_lrc(s).into_iter().map(|l| (l.ms, l.text)).collect()
        };
        let ok = |ms| (ms, "ok".to_string());
        assert_eq!(of("[00:01.00][00:02.00] ok"), [ok(1000), ok(2000)]);
        assert_eq!(of("[00:03] [00:01] ok"), [ok(1000), ok(3000)]);
        assert_eq!(of("[00:01.00][x2] ok"), [(1000, "[x2] ok".to_string())]);
        assert_eq!(
            parse_lrc(&"[00:01][00:02] a\n".repeat(MAX_LINES)).len(),
            MAX_LINES
        );
    }

    const FILE: &str = "version: '1.0'\nmetadata:\n  title: x\nlines:\n- text: ignored when words are there\n  start_ms: 1000\n  end_ms: 2000\n  words:\n  - text: 'I''m '\n    start_ms: 1000\n  - text: here\n    start_ms: 1500\n- text: \"again\"\n  start_ms: 9000\n  end_ms: 9500\nplain: |-\n  I'm here\n  - text: not a line\n";

    #[test]
    fn a_lyricsfile_gives_words_and_marks_long_silences() {
        let lines = parse_lyricsfile(FILE);
        let texts: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(texts, ["I'm here", "", "again", ""]);
        assert_eq!(
            lines[0].words,
            [
                LyricWord { ms: 1000, end: 3 },
                LyricWord { ms: 1500, end: 8 }
            ]
        );
        assert_eq!((lines[1].ms, lines[2].ms), (2000, 9000));
    }

    #[test]
    fn an_indented_lyricsfile_reads_the_same_and_only_for_its_own_length() {
        let mut nested = String::from("metadata:\n    duration_ms: 179000\n");
        let lines = FILE.split_once("lines:\n").unwrap().1;
        let lines = lines.split_once("plain:").unwrap().0;
        nested += "lines:\n";
        for row in lines.lines() {
            // Lines 4 deep, their keys 6, words 8 and the keys of a word 10.
            let indent = row.len() - row.trim_start().len();
            let word = indent == 4 || row.starts_with("  - ");
            let pad = if word { 6 } else { 4 };
            nested += &format!("{}{row}\n", " ".repeat(pad));
        }
        assert_eq!(lyricsfile_for(&nested, 180), parse_lyricsfile(FILE));
        assert!(lyricsfile_for(&nested, 240).is_empty());
        assert!(lyricsfile_for(FILE, 180).is_empty(), "no length to compare");
    }

    #[test]
    fn words_fill_one_after_another() {
        let lines = parse_lyricsfile(FILE);
        let half = lyric_frame(&lines, 1_650, 200.0, true);
        let word = SungWord {
            from: 3,
            to: 8,
            progress: 0.5,
        };
        assert_eq!(half.word, Some(word));
        assert_eq!(half.next_change_ms, Some(0));
        assert_eq!(
            lyric_frame(&lines, 1_150, 200.0, true).word.unwrap().from,
            0
        );
    }

    #[test]
    fn without_word_light_only_the_next_line_wakes() {
        let mut lines = parse_lyricsfile(FILE);
        let off = lyric_frame(&lines, 1_650, 200.0, false);
        assert_eq!((off.word, off.next_change_ms), (None, Some(250)));
        // The new line still moves into place.
        assert_eq!(
            lyric_frame(&lines, 1_000, 200.0, false).next_change_ms,
            Some(0)
        );
        lines.truncate(1);
        assert_eq!(
            lyric_frame(&lines, 1_650, 200.0, false).next_change_ms,
            None
        );
    }

    #[test]
    fn a_line_settles_and_then_waits_for_the_next() {
        let lines = parse_lrc("[00:01.00] a\n[00:05.00] b");
        let before = lyric_frame(&lines, 0, 200.0, true);
        assert_eq!((before.line, before.next_change_ms), (None, Some(900)));
        let entering = lyric_frame(&lines, 1_000, 200.0, true);
        assert_eq!((entering.line, entering.settle), (Some(0), 0.5));
        assert_eq!(entering.next_change_ms, Some(0));
        let settled = lyric_frame(&lines, 2_000, 200.0, true);
        assert_eq!((settled.settle, settled.next_change_ms), (1.0, Some(2_900)));
        assert_eq!(settled.word, None);
        assert_eq!(lyric_frame(&lines, 9_000, 200.0, true).next_change_ms, None);
    }

    #[test]
    fn lines_are_sorted_and_the_position_finds_its_line() {
        let json = r#"{"syncedLyrics": "[ar:x]\n[00:12.50] second\n[00:03.00] first\n[00:20.00]"}"#;
        let lines = synced_lyrics_of(json).unwrap();
        assert_eq!(lines.len(), 3);
        assert_eq!(line_at(&lines, 2_999), None);
        assert_eq!(line_at(&lines, 3_000), Some(0));
        assert_eq!(lines[line_at(&lines, 15_000).unwrap()].text, "second");
        assert_eq!(lines[line_at(&lines, 90_000).unwrap()].text, "");
        assert!(synced_lyrics_of(r#"{"syncedLyrics": null}"#)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn search_prefers_word_times_over_a_closer_length() {
        let json = r#"[
            {"duration": 100, "syncedLyrics": "[00:01.00] plain"},
            {"duration": 101, "hasWordSync": true, "lyricsfile": "lines:\n- text: a\n  start_ms: 1\n  words:\n  - text: a\n    start_ms: 1\n"},
            {"duration": 180, "hasWordSync": true, "syncedLyrics": "[00:01.00] other song"}
        ]"#;
        assert!(has_word_times(&best_search_lyrics(json, 100, &[]).unwrap()));
        assert!(best_search_lyrics(json, 300, &[]).unwrap().is_empty());
    }

    #[test]
    fn a_longer_version_is_taken_only_with_the_same_line_times() {
        let lrc = "[00:01.00] a\n[00:05.00] b\n[00:09.00] c\n[00:13.00] d";
        let trusted = synced_lyrics_of(&format!(r#"{{"syncedLyrics": "{lrc}"}}"#)).unwrap();
        let entry = |first_ms: u32| {
            let mut yaml = String::from("lines:\\n");
            for (i, text) in ["a", "b", "c", "d"].iter().enumerate() {
                let ms = first_ms + 4_000 * i as u32;
                yaml += &format!(
                    "- text: {text}\\n  start_ms: {ms}\\n  words:\\n  - text: {text}\\n    start_ms: {ms}\\n"
                );
            }
            format!(r#"[{{"duration": 227, "hasWordSync": true, "lyricsfile": "{yaml}"}}]"#)
        };
        let same = best_search_lyrics(&entry(1_200), 222, &trusted).unwrap();
        assert!(has_word_times(&same));
        // Another cut of the song, and nothing to compare with.
        assert!(best_search_lyrics(&entry(3_000), 222, &trusted)
            .unwrap()
            .is_empty());
        assert!(best_search_lyrics(&entry(1_200), 222, &[])
            .unwrap()
            .is_empty());
    }
}
