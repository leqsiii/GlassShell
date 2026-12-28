//! Time-synced lyrics, drawn the same way in the Glass Island, the player and the widget.
//!
//! Every line has one size and one weight, so nothing jumps when the next one comes: the list moves
//! up and the light passes on. A long line wraps. With Reduced Motion only the light changes. When
//! the song has word times, the words fill as they are sung.

use glass_core::lyrics::{lyric_frame, LyricFrame, LyricLine, SungWord};
use glass_core::{LyricsPrefs, T_DISPLAY, T_TITLE};
use std::mem::ManuallyDrop;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Brush, ID2D1LinearGradientBrush, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
    D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE, D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1,
};
use windows::Win32::Graphics::DirectWrite::{
    IDWriteTextLayout, DWRITE_HIT_TEST_METRICS, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_TEXT_METRICS, DWRITE_WORD_WRAPPING_WRAP,
};

use crate::motion::{ease_out_cubic, LYRIC_SWAP_MS, REDUCED_MOTION_FADE_MS};
use crate::surface::{FontWeight, GfxSurface, TextAlign};
use crate::theme::color_with_alpha;

/// Narrower than this, the lines take the size of a title.
const ROOMY_W: f32 = 280.0;
/// Line height of the UI font against its size.
const LINE_H: f32 = 1.33;
/// Rows of a wrapped line before it is cut.
const MAX_ROWS: f32 = 4.0;
/// How bright the lines are that do not sound.
const REST: f32 = 0.55;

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
    /// The line at the top while the user reads elsewhere in the song, with a fraction while it
    /// moves; `None` follows the music.
    pub browse: Option<f32>,
    /// The line under the pointer, when a click on it does something.
    pub hovered: Option<usize>,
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

/// Draws the lines around the one that sounds and fades them out at both ends of `area`. `rows` gets
/// the place of every line on screen and its number, for a click. Returns the song time until the
/// picture changes again (0 while something is moving), or `None` when it no longer will.
pub fn draw_lyrics(
    surface: &GfxSurface,
    area: D2D_RECT_F,
    lines: &[LyricLine],
    position_ms: u32,
    style: LyricsStyle,
    rows: &mut Vec<(D2D_RECT_F, usize)>,
) -> Option<u32> {
    let frame = lyrics_frame_at(lines, position_ms, style.motion, style.prefs);
    let e = ease_out_cubic(frame.settle);
    let width = (area.right - area.left).max(1.0);
    let ts = style.text_scale.clamp(0.85, 1.25);
    let (size, gap) = if width >= ROOMY_W {
        (T_DISPLAY * ts, 12.0)
    } else {
        (T_TITLE * ts, 8.0)
    };
    let row_h = size * LINE_H;
    let now = frame.line.map_or(-1, |i| i as i64);
    let line = |i: i64| -> Option<Line> {
        let text = match usize::try_from(i) {
            Ok(i) => lines.get(i)?.text.as_str(),
            // Before the first line.
            Err(_) if i == -1 => "",
            Err(_) => return None,
        };
        Line::new(surface, text, size, width, row_h)
    };

    // The line that sounds stands under one row of what was sung before it, or at the top when it
    // would reach the faded end from there.
    let under = row_h * 1.2;
    let anchor = |height: f32| {
        let top = area.top + row_h + gap;
        if top + height.max(row_h * 2.0) <= area.bottom - under {
            top
        } else {
            area.top
        }
    };
    let height = |i: i64| line(i).map_or(0.0, |l| l.height);
    let (center, stand, shift) = match style.browse {
        Some(at) => {
            let center = at.max(0.0).floor();
            let step = height(center as i64) + gap;
            (center as i64, anchor(row_h), (center - at) * step)
        }
        None => {
            let stand = anchor(height(now));
            let from = if style.motion && e < 1.0 && now >= 0 {
                let before = height(now - 1);
                anchor(before) + before + gap - stand
            } else {
                0.0
            };
            (now, stand, (1.0 - e) * from)
        }
    };

    let _fade = EdgeFade::push(surface, area, [stand - area.top, under], row_h);
    let mut show = |i: i64, top: f32, l: &Line| {
        // How much of the light of the current line this one has.
        let strong = match i - now {
            0 => e,
            -1 => 1.0 - e,
            _ => 0.0,
        };
        let rest = if style.browse.is_some() || style.hovered == usize::try_from(i).ok() {
            1.0
        } else {
            REST
        };
        let alpha = rest + (1.0 - rest) * strong;
        let origin = D2D_POINT_2F {
            x: area.left,
            y: top,
        };
        let sung = frame.word.filter(|_| i == now && l.layout.is_some());
        if let Some(word) = sung {
            l.draw(surface, origin, style.dim, style.dim, alpha);
            l.draw_sung(surface, origin, style.current, alpha * strong, word, size);
        } else {
            let color = mix(style.dim, style.current, strong);
            l.draw(surface, origin, color, style.dim, alpha);
        }
        let place = D2D_RECT_F {
            left: area.left,
            top: (top - gap * 0.5).max(area.top),
            right: area.right,
            bottom: (top + l.height + gap * 0.5).min(area.bottom),
        };
        if let (Ok(number), true) = (
            usize::try_from(i),
            l.layout.is_some() && place.bottom > place.top,
        ) {
            rows.push((place, number));
        }
    };
    let mut top = stand + shift;
    let mut i = center;
    while top < area.bottom {
        let Some(l) = line(i) else { break };
        show(i, top, &l);
        top += l.height + gap;
        i += 1;
    }
    let mut bottom = stand + shift - gap;
    let mut i = center - 1;
    while bottom > area.top {
        let Some(l) = line(i) else { break };
        show(i, bottom - l.height, &l);
        bottom -= l.height + gap;
        i -= 1;
    }
    frame.next_change_ms
}

/// Fades what is drawn at the top and the bottom of an area until it is dropped.
struct EdgeFade<'a> {
    surface: &'a GfxSurface,
    layers: Vec<D2D1_LAYER_PARAMETERS1>,
}

impl<'a> EdgeFade<'a> {
    fn push(
        surface: &'a GfxSurface,
        area: D2D_RECT_F,
        [room, under]: [f32; 2],
        row_h: f32,
    ) -> Self {
        let solid = D2D1_COLOR_F {
            a: 1.0,
            ..Default::default()
        };
        let clear = D2D1_COLOR_F::default();
        // The row over the current line stays readable, and without one the current line itself; the
        // last row may go further.
        let over = row_h * if room > 0.0 { 0.5 } else { 0.15 };
        let masks = [
            surface.get_or_create_vertical_gradient(clear, solid, area.top, area.top + over),
            surface.get_or_create_vertical_gradient(solid, clear, area.bottom - under, area.bottom),
        ];
        let mut layers = Vec::with_capacity(2);
        for mask in masks {
            // Without its mask an edge is cut instead of faded.
            let brush: Option<ID2D1Brush> = mask.ok().map(Into::into);
            let params = D2D1_LAYER_PARAMETERS1 {
                contentBounds: area,
                geometricMask: ManuallyDrop::new(None),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2::identity(),
                opacity: 1.0,
                opacityBrush: ManuallyDrop::new(brush),
                layerOptions: D2D1_LAYER_OPTIONS1_NONE,
            };
            // SAFETY: inside the caller's frame; `drop` pops every layer pushed here.
            unsafe { surface.d2d_ctx.PushLayer(&params, None) };
            layers.push(params);
        }
        Self { surface, layers }
    }
}

impl Drop for EdgeFade<'_> {
    fn drop(&mut self) {
        for layer in &mut self.layers {
            // SAFETY: one pop for every push; the brush is released once, after its layer is gone.
            unsafe {
                self.surface.d2d_ctx.PopLayer();
                ManuallyDrop::drop(&mut layer.opacityBrush);
            }
        }
    }
}

/// One line of the song, wrapped to the width of the list.
struct Line {
    /// `None` for a gap without words, which shows three dots.
    layout: Option<IDWriteTextLayout>,
    rtl: bool,
    width: f32,
    height: f32,
}

impl Line {
    fn new(surface: &GfxSurface, text: &str, size: f32, width: f32, row_h: f32) -> Option<Self> {
        let rtl = reads_right_to_left(text);
        if text.is_empty() {
            return Some(Self {
                layout: None,
                rtl,
                width,
                height: row_h,
            });
        }
        let font = surface
            .create_font_ex(size, FontWeight::Bold, TextAlign::Leading, rtl)
            .ok()?;
        let wide: Vec<u16> = text.encode_utf16().collect();
        let layout = surface
            .create_text_layout(&wide, &font, width, row_h * MAX_ROWS)
            .ok()?;
        let mut metrics = DWRITE_TEXT_METRICS::default();
        // SAFETY: calls on a layout this function owns; `metrics` is a local.
        unsafe {
            layout.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP).ok()?;
            layout
                .SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)
                .ok()?;
            layout.GetMetrics(&mut metrics).ok()?;
        }
        Some(Self {
            layout: Some(layout),
            rtl,
            width,
            height: metrics.height.max(row_h),
        })
    }

    /// `key` names the cached brush that every line borrows: fading colors must not fill the cache.
    fn draw(
        &self,
        surface: &GfxSurface,
        origin: D2D_POINT_2F,
        color: D2D1_COLOR_F,
        key: D2D1_COLOR_F,
        alpha: f32,
    ) {
        let Ok(brush) = surface.get_or_create_brush(key) else {
            return;
        };
        let ctx = &surface.d2d_ctx;
        // SAFETY: inside the caller's frame; the brush is cached and shared, so it is put back.
        unsafe {
            brush.SetColor(&color);
            brush.SetOpacity(alpha);
            if let Some(layout) = &self.layout {
                ctx.DrawTextLayout(origin, layout, &brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
            } else {
                let r = self.height * 0.11;
                for dot in 0..3 {
                    let point = D2D_POINT_2F {
                        x: origin.x + r + dot as f32 * r * 3.6,
                        y: origin.y + self.height * 0.5,
                    };
                    let dot = D2D1_ELLIPSE {
                        point,
                        radiusX: r,
                        radiusY: r,
                    };
                    ctx.FillEllipse(&dot, &brush);
                }
            }
            brush.SetColor(&key);
            brush.SetOpacity(1.0);
        }
    }

    /// The sung part over the dim line. The light has a soft front, so it never cuts a letter.
    fn draw_sung(
        &self,
        surface: &GfxSurface,
        origin: D2D_POINT_2F,
        color: D2D1_COLOR_F,
        alpha: f32,
        word: SungWord,
        size: f32,
    ) {
        let Some(layout) = self.layout.as_ref().filter(|_| word.to > 0) else {
            return;
        };
        let at = |position: u32, trailing: bool| {
            let (mut x, mut y) = (0.0, 0.0);
            let mut metrics = DWRITE_HIT_TEST_METRICS::default();
            // SAFETY: a call on a live layout with locals to write to.
            unsafe { layout.HitTestTextPosition(position, trailing, &mut x, &mut y, &mut metrics) }
                .is_ok()
                .then_some((x, metrics.top, metrics.height))
        };
        let (Some(from), Some(to)) = (at(word.from, false), at(word.to - 1, true)) else {
            return;
        };
        // A word that starts a new row fills from where that row's reading begins.
        let start = if from.1 == to.1 {
            from.0
        } else if self.rtl {
            self.width
        } else {
            0.0
        };
        let front = origin.x + start + (to.0 - start) * word.progress;
        // The soft part runs ahead of the voice only inside the word.
        let soft = size * if self.rtl { -1.0 } else { 1.0 } * (1.0 - word.progress).max(0.02);
        // One cached brush for every line: its ends move, not its stops.
        let Ok(light) = surface.get_or_create_horizontal_gradient(
            color,
            color_with_alpha(color, 0.0),
            0.0,
            1.0,
        ) else {
            return;
        };
        let row = |top: f32, bottom: f32| D2D_RECT_F {
            left: origin.x,
            top: origin.y + top,
            right: origin.x + self.width,
            bottom: origin.y + bottom,
        };
        let far = origin.x
            + if self.rtl {
                -self.width
            } else {
                self.width * 2.0
            };
        // SAFETY: inside the caller's frame; the clip is popped and the shared brush put back.
        unsafe {
            light.SetOpacity(alpha);
            // Rows over the one being sung are lit whole.
            if to.1 > 1.0 {
                fill_clipped(
                    surface,
                    layout,
                    origin,
                    &light,
                    row(0.0, to.1),
                    far,
                    far + soft,
                );
            }
            let edge = row(to.1, to.1 + to.2);
            fill_clipped(surface, layout, origin, &light, edge, front, front + soft);
            light.SetOpacity(1.0);
            light.SetStartPoint(D2D_POINT_2F { x: 0.0, y: 0.0 });
            light.SetEndPoint(D2D_POINT_2F { x: 1.0, y: 0.0 });
        }
    }
}

/// # Safety
/// Call between `BeginDraw` and `EndDraw` of `surface`.
unsafe fn fill_clipped(
    surface: &GfxSurface,
    layout: &IDWriteTextLayout,
    origin: D2D_POINT_2F,
    light: &ID2D1LinearGradientBrush,
    clip: D2D_RECT_F,
    from: f32,
    to: f32,
) {
    light.SetStartPoint(D2D_POINT_2F { x: from, y: 0.0 });
    light.SetEndPoint(D2D_POINT_2F { x: to, y: 0.0 });
    let ctx = &surface.d2d_ctx;
    ctx.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    ctx.DrawTextLayout(origin, layout, light, D2D1_DRAW_TEXT_OPTIONS_NONE);
    ctx.PopAxisAlignedClip();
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
