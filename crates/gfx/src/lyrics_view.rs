//! Time-synced lyrics, drawn the same way in the Glass Island, the player and the widget.
//!
//! The current line is large, the others small and dim. A new line rises into place; with
//! Reduced Motion it only fades. When the song has word times, the words fill as they are sung.

use glass_core::lyrics::{lyric_frame, LyricFrame, LyricLine, SungWord};
use glass_core::{LyricsPrefs, T_BODY, T_SECONDARY, T_TITLE};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP,
};
use windows::Win32::Graphics::DirectWrite::{DWRITE_HIT_TEST_METRICS, DWRITE_WORD_WRAPPING_WRAP};

use crate::motion::{ease_out_cubic, LYRIC_SWAP_MS, REDUCED_MOTION_FADE_MS};
use crate::surface::{FontWeight, GfxSurface, TextAlign};

/// Height of one line at 100% text, and the distance a line travels when the next one arrives.
pub const LYRIC_ROW_H: f32 = 22.0;
const NOTE: &str = "\u{266a}";

#[derive(Debug, Clone, Copy)]
pub struct LyricsStyle {
    /// The line that sounds, and its sung words.
    pub current: D2D1_COLOR_F,
    /// Every other line, and the words not sung yet.
    pub dim: D2D1_COLOR_F,
    pub text_scale: f32,
    /// `false` with Reduced Motion.
    pub motion: bool,
    /// The user's shared lyrics settings: word by word, and the shift against the music.
    pub prefs: LyricsPrefs,
}

/// Right-to-left by the lyrics' own script: the fill must run the way the words are read.
fn reads_right_to_left(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(c, '\u{0590}'..='\u{08FF}' | '\u{FB1D}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFF}')
    })
}

/// The frame every surface shows at `position_ms` of the song, with the user's shift and the motion
/// setting applied. A timer that waits for the next change must ask here too, not `lyric_frame`.
pub fn lyrics_frame_at(
    lines: &[LyricLine],
    position_ms: u32,
    motion: bool,
    prefs: LyricsPrefs,
) -> LyricFrame {
    let swap_ms = if motion {
        LYRIC_SWAP_MS
    } else {
        REDUCED_MOTION_FADE_MS
    };
    // Plus shows the words earlier.
    let shifted = i64::from(position_ms) + i64::from(prefs.offset_ms);
    lyric_frame(lines, shifted, swap_ms, prefs.words)
}

/// Draws as many rows as fit in `area`. Returns the song time until the picture changes again
/// (0 while something is moving), or `None` when it no longer will.
pub fn draw_lyrics(
    surface: &GfxSurface,
    area: D2D_RECT_F,
    lines: &[LyricLine],
    position_ms: u32,
    style: LyricsStyle,
) -> Option<u32> {
    let frame = lyrics_frame_at(lines, position_ms, style.motion, style.prefs);
    let e = ease_out_cubic(frame.settle);
    // Larger text takes higher rows, and fewer of them, up to one that fills the area.
    let ts = style
        .text_scale
        .min((area.bottom - area.top) / LYRIC_ROW_H)
        .max(0.85);
    let row_h = LYRIC_ROW_H * ts.max(1.0);
    let rise = if style.motion { (1.0 - e) * row_h } else { 0.0 };
    let big = [T_TITLE, T_BODY, T_SECONDARY].map(|s| s * ts);
    let small = T_SECONDARY * ts;
    let width = (area.right - area.left).max(1.0);

    let rows = (((area.bottom - area.top) / row_h) as i64).max(1);
    // Lines shown above the current one.
    let above = (rows - 1) / 2;
    let top = area.top + ((area.bottom - area.top) - rows as f32 * row_h) * 0.5;
    let now = frame.line.map_or(-1, |i| i as i64);
    let text_of = |i: i64| match usize::try_from(i) {
        Ok(i) => lines
            .get(i)
            .map(|l| if l.text.is_empty() { NOTE } else { &l.text }),
        // Before the first line.
        Err(_) => (i == -1).then_some(NOTE),
    };

    // SAFETY: drawing on the surface's device context inside the caller's frame; the clip is
    // popped before returning.
    unsafe {
        surface
            .d2d_ctx
            .PushAxisAlignedClip(&area, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    }
    // A line too long for one row takes two, and the lines under it move down.
    let current = text_of(now).filter(|t| *t != NOTE).map(|text| {
        Row {
            surface,
            text,
            left: area.left,
            top: 0.0,
            width,
            height: row_h,
            wraps: false,
            brush_key: style.dim,
        }
        .fitting(&big)
    });
    let wraps = current.is_some_and(|(_, fits)| !fits) && rows > 1;
    for k in -(above + 1)..(rows - above) {
        let Some(text) = text_of(now + k) else {
            continue;
        };
        // How much of the "current line" look this row has.
        let strong = match k {
            0 => e,
            -1 if style.motion => 1.0 - e,
            _ => 0.0,
        };
        // The last row is the one a wrapped line pushes out.
        let last = rows - above - 1 - i64::from(wraps);
        let shown = if k < -above {
            1.0 - e
        } else if k > last && k > 0 {
            continue;
        } else if k == last && k > 0 {
            e
        } else {
            1.0
        };
        let depth = match k {
            -1..=1 => 1.0,
            _ => 0.6,
        } * if k < 0 { 0.7 } else { 1.0 };
        let below = if wraps && k > 0 { row_h } else { 0.0 };
        let height = if wraps && k == 0 { 2.0 * row_h } else { row_h };
        let row = Row {
            surface,
            text,
            left: area.left,
            top: top + row_h * (above + k) as f32 + below + rise,
            width,
            height,
            wraps: wraps && k == 0,
            brush_key: style.dim,
        };
        // Without motion a line has its final size at once and only its color changes.
        if strong <= 0.01 && (style.motion || k != 0) {
            row.draw(
                small,
                FontWeight::Regular,
                style.dim,
                shown * depth,
                None,
                1.0,
            );
            continue;
        }
        // One drawing that grows and brightens: two sizes on top of each other read as a double.
        let (size, _) = row.fitting(&big);
        let size = if wraps && k == 0 { big[1] } else { size };
        let grown = if style.motion { strong } else { 1.0 };
        let scale = small / size + (1.0 - small / size) * grown;
        let weight = if grown > 0.5 {
            FontWeight::SemiBold
        } else {
            FontWeight::Regular
        };
        let alpha = shown * (depth + (1.0 - depth) * strong);
        match frame.word.filter(|_| k == 0 && text != NOTE) {
            Some(word) => {
                row.draw(size, weight, style.dim, alpha, None, scale);
                row.draw(
                    size,
                    weight,
                    style.current,
                    alpha * strong,
                    Some(word),
                    scale,
                );
            }
            None => {
                let color = mix(style.dim, style.current, strong);
                row.draw(size, weight, color, alpha, None, scale);
            }
        }
    }
    unsafe { surface.d2d_ctx.PopAxisAlignedClip() };
    frame.next_change_ms
}

struct Row<'a> {
    surface: &'a GfxSurface,
    text: &'a str,
    left: f32,
    top: f32,
    width: f32,
    /// One row, or two for a wrapped line.
    height: f32,
    wraps: bool,
    /// The cached brush every row borrows: fading colors must not fill the brush cache.
    brush_key: D2D1_COLOR_F,
}

impl Row<'_> {
    /// The largest size at which the line fits one row, and whether any does.
    fn fitting(&self, sizes: &[f32; 3]) -> (f32, bool) {
        sizes
            .iter()
            .copied()
            .find(|&size| {
                self.surface
                    .create_font_ex(size, FontWeight::SemiBold, TextAlign::Center, false)
                    .is_ok_and(|f| self.surface.measure_text_width(self.text, &f) <= self.width)
            })
            .map_or((sizes[2], false), |size| (size, true))
    }

    /// With `sung`, only the part of the line that has been sung is drawn. `scale` shrinks the
    /// text about its centre.
    fn draw(
        &self,
        size: f32,
        weight: FontWeight,
        color: D2D1_COLOR_F,
        alpha: f32,
        sung: Option<SungWord>,
        scale: f32,
    ) {
        if alpha <= 0.01 || sung.is_some_and(|w| w.to == 0) {
            return;
        }
        let rtl = reads_right_to_left(self.text);
        let (Ok(font), Ok(brush)) = (
            self.surface
                .create_font_ex(size, weight, TextAlign::Center, rtl),
            self.surface.get_or_create_brush(self.brush_key),
        ) else {
            return;
        };
        let wide: Vec<u16> = self.text.encode_utf16().collect();
        let Ok(layout) = self
            .surface
            .create_text_layout(&wide, &font, self.width, self.height)
        else {
            return;
        };
        let ctx = &self.surface.d2d_ctx;
        let origin = D2D_POINT_2F {
            x: self.left,
            y: self.top,
        };
        // SAFETY: the layout and the brush live through these calls on the UI thread; the
        // transform is put back and every clip popped before returning.
        unsafe {
            if self.wraps && layout.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP).is_err() {
                return;
            }
            // Where the fill is: above this line everything is sung, on it up to the edge.
            let mut clips = [None, None];
            if let Some(word) = sung {
                let at = |position: u32, trailing: bool| {
                    let (mut x, mut y) = (0.0, 0.0);
                    let mut metrics = DWRITE_HIT_TEST_METRICS::default();
                    layout
                        .HitTestTextPosition(position, trailing, &mut x, &mut y, &mut metrics)
                        .is_ok()
                        .then_some((x, metrics.top, metrics.height))
                };
                let (Some(from), Some(to)) = (at(word.from, false), at(word.to - 1, true)) else {
                    return;
                };
                // A word that starts a new line fills from where that line's reading begins.
                let start = if from.1 == to.1 {
                    from.0
                } else if rtl {
                    self.width
                } else {
                    0.0
                };
                let edge = self.left + start + (to.0 - start) * word.progress;
                let line_top = self.top + to.1;
                let right_edge = self.left + self.width;
                let (left, right) = if rtl {
                    (edge, right_edge)
                } else {
                    (self.left, edge)
                };
                // A centred line does not start at 0: compare with where the first one does.
                let wrapped_below = at(0, false).is_some_and(|first| to.1 > first.1 + 1.0);
                clips = [
                    wrapped_below.then_some(D2D_RECT_F {
                        left: self.left,
                        top: self.top,
                        right: right_edge,
                        bottom: line_top,
                    }),
                    Some(D2D_RECT_F {
                        left,
                        top: line_top,
                        right,
                        bottom: line_top + to.2,
                    }),
                ];
            }
            let mut old = Matrix3x2::identity();
            ctx.GetTransform(&mut old);
            if scale < 0.999 {
                let (cx, cy) = (self.left + self.width * 0.5, self.top + self.height * 0.5);
                let shrink = Matrix3x2 {
                    M11: scale,
                    M12: 0.0,
                    M21: 0.0,
                    M22: scale,
                    M31: cx * (1.0 - scale),
                    M32: cy * (1.0 - scale),
                };
                ctx.SetTransform(&(shrink * old));
            }
            brush.SetColor(&color);
            brush.SetOpacity(alpha);
            let text = || {
                ctx.DrawTextLayout(origin, &layout, &brush, D2D1_DRAW_TEXT_OPTIONS_CLIP);
            };
            if sung.is_none() {
                text();
            }
            for clip in clips.iter().flatten() {
                ctx.PushAxisAlignedClip(clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                text();
                ctx.PopAxisAlignedClip();
            }
            // The brush is cached and shared.
            brush.SetColor(&self.brush_key);
            brush.SetOpacity(1.0);
            ctx.SetTransform(&old);
        }
    }
}

fn mix(a: D2D1_COLOR_F, b: D2D1_COLOR_F, t: f32) -> D2D1_COLOR_F {
    let t = t.clamp(0.0, 1.0);
    D2D1_COLOR_F {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

/// Wall time to wait for a change `song_ms` away at this playback rate, never below `min_ms`.
pub fn lyric_wake_ms(song_ms: u32, playback_rate_x100: u16, min_ms: u32) -> u32 {
    let rate = u32::from(playback_rate_x100.clamp(25, 400));
    (song_ms.saturating_mul(100) / rate).max(min_ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(ms: u32) -> LyricLine {
        LyricLine {
            ms,
            text: "la".into(),
            end_ms: None,
            words: Vec::new(),
        }
    }

    #[test]
    fn the_timer_waits_for_the_same_change_that_is_drawn() {
        let lines = [line(10_000), line(14_000)];
        for motion in [true, false] {
            for offset_ms in [-3_000, -1_000, 0, 1_000, 3_000] {
                let prefs = LyricsPrefs {
                    enabled: true,
                    words: true,
                    offset_ms,
                };
                // From the start of the song and from its middle.
                for at in [0, 500, 6_000] {
                    let frame = lyrics_frame_at(&lines, at, motion, prefs);
                    let wait = frame.next_change_ms.unwrap();
                    assert_eq!(frame.line, None);
                    // The next line starts exactly then, not a millisecond before.
                    let line_at = |ms| lyrics_frame_at(&lines, ms, motion, prefs).line;
                    assert_eq!(line_at(at + wait), Some(0), "offset {offset_ms}");
                    assert_eq!(line_at(at + wait - 1), None, "offset {offset_ms}");
                }
            }
        }
        let plus = LyricsPrefs {
            enabled: true,
            words: true,
            offset_ms: 1_000,
        };
        let wait = lyrics_frame_at(&lines, 8_000, true, plus)
            .next_change_ms
            .unwrap();
        assert_eq!(wait, 900);
        assert_eq!(
            [50, 100, 200].map(|rate| lyric_wake_ms(wait, rate, 10)),
            [1_800, 900, 450]
        );
    }
}
