//! The lyrics view: the large lines, shared by the Islands and the player, and the Islands' card.
//!
//! It takes the place of the player until the user closes it with the button that opened it. A click
//! on a line plays from there. The wheel reads elsewhere in the song and the list returns by itself.

use crate::island_common::{draw_text_solid, IslandPaint};
use crate::island_tabs::{draw_transport_row, TabState};
use crate::notch_island::{
    live_media_position_ms, media_artist_display, media_position_anchor, NotchHitAction,
};
use glass_core::config::LogLevel;
use glass_core::logging::log_once;
use glass_core::lyrics::LyricLine;
use glass_core::{LyricsPrefs, Spring};
use glass_gfx::{
    color_with_alpha, draw_lyrics, draw_synchronized_soundwave, draw_vec_lyrics, draw_vec_swap,
    lyric_wake_ms, lyrics_frame_at, FontWeight, GfxSurface, LyricsStyle, TextAlign,
};
use glass_win_shell::{format_media_duration, LyricsState, MediaTrackInfo};
use std::time::{Duration, Instant};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT;

/// Height of the Island with this view.
pub(crate) const LYRICS_CARD_H: f32 = 300.0;
const ART: f32 = 44.0;
/// Side of the button that opens this view and closes it.
pub(crate) const LYRICS_BUTTON: f32 = 28.0;
/// Four lines of one row each, the last one fading.
pub(crate) const STAGE_H: f32 = 160.0;
/// How long the list stays where the user scrolled it.
const BROWSE_FOR: Duration = Duration::from_secs(4);

/// Where the user reads while the song plays on.
pub(crate) struct LyricsBrowse {
    view: Spring,
    until: Option<Instant>,
    returning: bool,
    /// The line that sounds and the number of lines, as last drawn.
    line: f32,
    count: usize,
}

impl Default for LyricsBrowse {
    fn default() -> Self {
        Self {
            view: Spring::new(0.0, glass_gfx::snappy_spring(true)),
            until: None,
            returning: false,
            line: 0.0,
            count: 0,
        }
    }
}

impl LyricsBrowse {
    fn position(&self) -> Option<f32> {
        (self.until.is_some() || self.returning).then_some(self.view.value)
    }

    /// Moves by whole wheel notches (positive is up). `true` when the list has to move.
    pub(crate) fn scroll_notches(&mut self, notches: i32, animate: bool) -> bool {
        if notches == 0 || self.count == 0 {
            return false;
        }
        if self.position().is_none() {
            self.view.snap(self.line);
        }
        let target = (self.view.target - notches as f32).clamp(0.0, (self.count - 1) as f32);
        if animate {
            self.view.set_target(target);
        } else {
            self.view.snap(target);
        }
        self.returning = false;
        self.until = Some(Instant::now() + BROWSE_FOR);
        true
    }

    /// Goes back to the line that sounds.
    pub(crate) fn follow(&mut self) {
        self.returning = self.position().is_some();
        self.until = None;
    }

    /// Ends reading elsewhere when its time is over. `true` when the list starts to move back.
    pub(crate) fn expire(&mut self) -> bool {
        let over = self.until.is_some_and(|until| Instant::now() >= until);
        if over {
            self.follow();
        }
        over
    }

    /// Needs frames although nothing the user did asked for them.
    pub(crate) fn is_returning(&self) -> bool {
        self.returning
    }

    pub(crate) fn step(&mut self, dt: f32, animate: bool) -> bool {
        if self.position().is_none() {
            return false;
        }
        if self.returning {
            self.view.set_target(self.line);
        }
        let moving = if animate {
            self.view.step(dt)
        } else {
            self.view.snap(self.view.target);
            false
        };
        // One more frame draws the list where the music has it.
        moving || std::mem::take(&mut self.returning)
    }
}

/// The song time of the player's clock, which goes on between two reports of the player.
pub(crate) fn media_clock_ms(
    signature: &mut String,
    base_secs: &mut f64,
    anchor: &mut Instant,
    m: &MediaTrackInfo,
) -> u32 {
    let now = format!(
        "{}|{}|{:?}|{}|{}|{}",
        m.source_app,
        m.title,
        m.position_sample,
        m.duration_secs,
        m.is_live as u8,
        m.playback_rate_x100
    );
    if *signature != now {
        *signature = now;
        (*base_secs, *anchor) = media_position_anchor(m);
    }
    if m.is_live {
        return m.position_secs.saturating_mul(1000);
    }
    live_media_position_ms(
        *base_secs,
        anchor.elapsed().as_secs_f64() * (m.playback_rate_x100 as f64 / 100.0).clamp(0.25, 4.0),
        m.duration_secs,
        m.is_playing,
    )
}

pub(crate) fn art_rect(content: D2D_RECT_F, rtl: bool) -> D2D_RECT_F {
    let left = if rtl {
        content.right - ART
    } else {
        content.left
    };
    D2D_RECT_F {
        left,
        top: content.top,
        right: left + ART,
        bottom: content.top + ART,
    }
}

/// The second of the song a click on `line` jumps to. The user's shift moves the words, not the
/// music, so it is taken back.
fn second_of_line(line: &LyricLine, offset_ms: i32) -> u32 {
    let ms = (i64::from(line.ms) - i64::from(offset_ms)).max(0) / 1000;
    u32::try_from(ms).unwrap_or(u32::MAX)
}

/// What the large lines need from the view around them.
pub(crate) struct LyricsStage<'a> {
    pub area: D2D_RECT_F,
    pub lyrics: &'a LyricsState,
    pub m: &'a MediaTrackInfo,
    pub at_ms: u32,
    pub prefs: LyricsPrefs,
    pub current: D2D1_COLOR_F,
    pub dim: D2D1_COLOR_F,
    pub text_scale: f32,
    pub motion: bool,
    /// The second of the line under the pointer.
    pub hovered: Option<u32>,
    pub lang: glass_core::UiLang,
}

/// Draws the lines, or why there are none. `rows` gets the place of every line a click can play from
/// and its second. Returns the wall time until the picture changes.
///
/// # Safety
/// Call between `BeginDraw` and `EndDraw` of `surface`.
pub(crate) unsafe fn draw_lyrics_stage(
    surface: &GfxSurface,
    stage: &LyricsStage,
    browse: &mut LyricsBrowse,
    rows: &mut Vec<(D2D_RECT_F, u32)>,
) -> Option<u32> {
    let LyricsStage {
        m, at_ms, prefs, ..
    } = *stage;
    let mut change_in = stage.lyrics.look_again_ms();
    if let Some(key) = stage.lyrics.message_key() {
        draw_text_solid(
            surface,
            stage.lang.t(key),
            (glass_core::T_BODY * stage.text_scale).min(15.0),
            FontWeight::Regular,
            TextAlign::Center,
            stage.lang.is_rtl(),
            stage.area,
            stage.dim,
        );
    }
    if let LyricsState::Found(lines) = stage.lyrics {
        // Another song: its lines have nothing to do with the place the user was at.
        if browse.count != lines.len() {
            *browse = LyricsBrowse::default();
        }
        browse.expire();
        browse.line = lyrics_frame_at(lines, at_ms, stage.motion, prefs)
            .line
            .unwrap_or(0) as f32;
        browse.count = lines.len();
        let second = |line: &LyricLine| second_of_line(line, prefs.offset_ms);
        let mut drawn = Vec::new();
        change_in = draw_lyrics(
            surface,
            stage.area,
            lines,
            at_ms,
            LyricsStyle {
                current: stage.current,
                dim: stage.dim,
                text_scale: stage.text_scale,
                motion: stage.motion,
                prefs,
                browse: browse.position(),
                hovered: stage
                    .hovered
                    .and_then(|at| lines.iter().position(|line| second(line) == at)),
            },
            &mut drawn,
        )
        .filter(|_| m.is_playing)
        .map(|ms| lyric_wake_ms(ms, m.playback_rate_x100, 10));
        if !m.is_live && m.seek_enabled && m.duration_secs > 0 {
            rows.extend(drawn.into_iter().map(|(r, n)| (r, second(&lines[n]))));
        }
    }
    let back_in = browse.until.map(|until| {
        let left = until.saturating_duration_since(Instant::now()).as_millis();
        (left as u32).max(10)
    });
    [change_in, back_in].into_iter().flatten().min()
}

pub(crate) struct LyricsCard<'a> {
    pub content: D2D_RECT_F,
    pub m: &'a MediaTrackInfo,
    pub lyrics: &'a LyricsState,
    pub at_ms: u32,
    pub prefs: LyricsPrefs,
    /// `None` when the visualizer is off.
    pub wave: Option<&'a [f32]>,
    pub seek_track: D2D1_COLOR_F,
}

pub(crate) struct LyricsCardDrawn {
    /// Wall time until the picture changes.
    pub wake: Option<u32>,
    pub seek_bar: Option<(D2D_RECT_F, u32)>,
}

/// The button that opens the view and closes it, at the far end of `row`; lit while the view is open.
///
/// # Safety
/// Call between `BeginDraw` and `EndDraw` of `paint.surface`.
pub(crate) unsafe fn draw_lyrics_button(
    paint: &IslandPaint,
    row: D2D_RECT_F,
    open: bool,
    state: &TabState,
    hits: &mut Vec<(D2D_RECT_F, NotchHitAction)>,
) {
    let act = NotchHitAction::LyricsMode;
    draw_row_button(paint, row, open, act, draw_vec_lyrics, state, hits);
}

/// The button that goes to the next player, in the look of the lyrics button.
///
/// # Safety
/// Call between `BeginDraw` and `EndDraw` of `paint.surface`.
pub(crate) unsafe fn draw_source_button(
    paint: &IslandPaint,
    row: D2D_RECT_F,
    state: &TabState,
    hits: &mut Vec<(D2D_RECT_F, NotchHitAction)>,
) {
    let act = NotchHitAction::CycleSource;
    draw_row_button(paint, row, false, act, draw_vec_swap, state, hits);
}

unsafe fn draw_row_button(
    paint: &IslandPaint,
    row: D2D_RECT_F,
    open: bool,
    act: NotchHitAction,
    icon: fn(&GfxSurface, f32, f32, f32, D2D1_COLOR_F) -> windows::core::Result<()>,
    state: &TabState,
    hits: &mut Vec<(D2D_RECT_F, NotchHitAction)>,
) {
    let IslandPaint {
        surface,
        tokens,
        glass_hover,
        fg_primary,
        fg_secondary,
        rtl,
        ..
    } = *paint;
    let left = if rtl {
        row.left
    } else {
        row.right - LYRICS_BUTTON
    };
    let (cx, cy) = (left + LYRICS_BUTTON * 0.5, (row.top + row.bottom) * 0.5);
    let place = D2D_RECT_F {
        left,
        top: cy - LYRICS_BUTTON * 0.5,
        right: left + LYRICS_BUTTON,
        bottom: cy + LYRICS_BUTTON * 0.5,
    };
    (state.light)(act).draw_fill(
        surface,
        place,
        tokens.radii.control,
        if open {
            glass_hover
        } else {
            color_with_alpha(glass_hover, 0.0)
        },
        glass_hover,
        tokens,
        1.0,
    );
    let color = if open { fg_primary } else { fg_secondary };
    if let Err(e) = icon(surface, cx, cy, 16.0, color) {
        log_once(LogLevel::Warn, "island", &format!("{act:?} button: {e}"));
    }
    hits.push((place, act));
}

/// Everything but the cover, which each Island draws from its own cache at [`art_rect`].
///
/// # Safety
/// Call between `BeginDraw` and `EndDraw` of `paint.surface`.
pub(crate) unsafe fn draw_lyrics_card(
    paint: &IslandPaint,
    card: &LyricsCard,
    browse: &mut LyricsBrowse,
    state: &TabState,
    hits: &mut Vec<(D2D_RECT_F, NotchHitAction)>,
) -> LyricsCardDrawn {
    let IslandPaint {
        surface,
        tokens,
        fg_primary,
        fg_secondary,
        viz_start,
        viz_end,
        ts,
        rtl,
        lang,
        ..
    } = *paint;
    let LyricsCard { content, m, .. } = *card;
    let header = D2D_RECT_F {
        bottom: content.top + ART,
        ..content
    };

    // Song, then the small wave and the way out at the far end.
    let wave_w = 28.0;
    let (wave_l, text_l, text_r) = if rtl {
        let wave_l = content.left + LYRICS_BUTTON + 8.0;
        (wave_l, wave_l + wave_w + 8.0, content.right - ART - 12.0)
    } else {
        let wave_l = content.right - LYRICS_BUTTON - 8.0 - wave_w;
        (wave_l, content.left + ART + 12.0, wave_l - 8.0)
    };
    for (text, size, weight, top, height, color) in [
        (
            m.title.as_str(),
            (glass_core::T_TITLE * ts).min(17.0),
            FontWeight::SemiBold,
            3.0,
            20.0,
            fg_primary,
        ),
        (
            media_artist_display(m).as_str(),
            (glass_core::T_SECONDARY * ts).min(13.5),
            FontWeight::Regular,
            23.0,
            18.0,
            fg_secondary,
        ),
    ] {
        let row = D2D_RECT_F {
            left: text_l,
            top: header.top + top,
            right: text_r,
            bottom: header.top + top + height,
        };
        draw_text_solid(
            surface,
            text,
            size,
            weight,
            TextAlign::Leading,
            rtl,
            row,
            color,
        );
    }
    hits.push((header, NotchHitAction::FocusMediaApp));
    if let Some(bars) = card.wave {
        let middle = (header.top + header.bottom) * 0.5;
        let area = D2D_RECT_F {
            left: wave_l,
            top: middle - 10.0,
            right: wave_l + wave_w,
            bottom: middle + 10.0,
        };
        draw_synchronized_soundwave(
            surface,
            area,
            bars,
            1.0,
            m.is_playing,
            viz_start,
            viz_end,
            fg_primary,
            1.0,
        );
    }
    draw_lyrics_button(paint, header, true, state, hits);

    let stage = D2D_RECT_F {
        top: header.bottom + 10.0,
        bottom: header.bottom + 10.0 + STAGE_H,
        ..content
    };
    let can_seek = !m.is_live && m.seek_enabled && m.duration_secs > 0;
    let mut rows = Vec::new();
    let wake = draw_lyrics_stage(
        surface,
        &LyricsStage {
            area: stage,
            lyrics: card.lyrics,
            m,
            at_ms: card.at_ms,
            prefs: card.prefs,
            current: fg_primary,
            dim: fg_secondary,
            text_scale: ts,
            motion: tokens.motion.enabled,
            hovered: match state.hover_action {
                Some(NotchHitAction::PlayLineAt(at)) => Some(at),
                _ => None,
            },
            lang,
        },
        browse,
        &mut rows,
    );
    hits.extend(
        rows.into_iter()
            .map(|(row, at)| (row, NotchHitAction::PlayLineAt(at))),
    );

    // Seek bar, then the times at both ends of the buttons.
    let bar_y = stage.bottom + 10.0;
    let track = D2D_RECT_F {
        top: bar_y - 2.0,
        bottom: bar_y + 2.0,
        ..content
    };
    let played = if m.duration_secs > 0 && !m.is_live {
        card.at_ms as f32 / (m.duration_secs as f32 * 1000.0)
    } else {
        0.0
    };
    let filled = D2D_RECT_F {
        right: track.left + (track.right - track.left) * played.clamp(0.0, 1.0),
        ..track
    };
    let pill = |rect: D2D_RECT_F| D2D1_ROUNDED_RECT {
        rect,
        radiusX: (rect.bottom - rect.top) * 0.5,
        radiusY: (rect.bottom - rect.top) * 0.5,
    };
    if let Ok(brush) = surface.get_or_create_brush(card.seek_track) {
        surface.d2d_ctx.FillRoundedRectangle(&pill(track), &brush);
    }
    if filled.right - filled.left >= 4.0 {
        if let Ok(brush) =
            surface.get_or_create_horizontal_gradient(viz_start, viz_end, track.left, track.right)
        {
            surface.d2d_ctx.FillRoundedRectangle(&pill(filled), &brush);
        }
    }
    let buttons_y = bar_y + 28.0;
    let times = D2D_RECT_F {
        top: buttons_y - 8.0,
        bottom: buttons_y + 8.0,
        ..content
    };
    // A live stream has no length to show.
    for (secs, align) in [
        (card.at_ms / 1000, TextAlign::Leading),
        (m.duration_secs, TextAlign::Trailing),
    ]
    .into_iter()
    .filter(|_| m.duration_secs > 0 && !m.is_live)
    {
        surface.draw_tabular_line(
            &format_media_duration(secs),
            (glass_core::T_CAPTION * ts).min(12.5),
            FontWeight::Medium,
            align,
            false,
            times,
            fg_secondary,
        );
    }
    draw_transport_row(paint, content, buttons_y, m, false, state, hits);

    LyricsCardDrawn {
        wake,
        seek_bar: can_seek.then_some((track, m.duration_secs)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reading_elsewhere_stays_in_the_song_and_returns_to_the_music() {
        let mut browse = LyricsBrowse::default();
        assert!(!browse.scroll_notches(-1, false), "nothing is drawn yet");
        (browse.line, browse.count) = (5.0, 8);
        assert_eq!(browse.position(), None);
        assert!(browse.scroll_notches(-1, false));
        assert_eq!(browse.position(), Some(6.0));
        browse.scroll_notches(-50, false);
        assert_eq!(browse.position(), Some(7.0));
        browse.scroll_notches(50, false);
        assert_eq!(browse.position(), Some(0.0));
        assert!(!browse.expire(), "the time is not over");
        browse.until = Some(Instant::now());
        assert!(browse.expire());
        // The music went on meanwhile.
        browse.line = 6.0;
        assert!(browse.step(0.016, false));
        assert_eq!((browse.view.value, browse.position()), (6.0, None));
        assert!(!browse.step(0.016, false), "no frames once it follows");
    }

    #[test]
    fn a_click_on_a_line_takes_the_shift_back() {
        let line = LyricLine {
            ms: 12_900,
            ..Default::default()
        };
        assert_eq!(second_of_line(&line, 0), 12);
        assert_eq!(second_of_line(&line, 1_000), 11);
        assert_eq!(second_of_line(&line, 20_000), 0);
    }

    #[test]
    fn the_parts_fit_the_height() {
        // Header 6 or 12 from the top, buttons 18 high from their middle, 10 or 12 below.
        let parts = ART + 10.0 + STAGE_H + 10.0 + 28.0 + 18.0;
        assert!(16.0 + parts + 10.0 <= LYRICS_CARD_H);
        const {
            assert!(
                LYRICS_CARD_H + crate::island_notice::NOTICE_H
                    <= crate::notch_island::NOTCH_MAX_EXT_DIP
            )
        };
    }
}
