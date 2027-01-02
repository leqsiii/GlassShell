//! Drawing shared by the TopBar notch and the standalone Glass Island.

use crate::media_banner::{text_swap_alphas, SWAP_SLIDE_DIP};
use crate::notch_island::media_second_line;
use glass_gfx::{
    color_with_alpha, draw_vec_media_next, draw_vec_media_pause, draw_vec_media_play,
    draw_vec_media_prev, ControlLight, DesignTokens, FontWeight, GfxSurface, IconBitmap, TextAlign,
};
use glass_win_shell::MediaTrackInfo;
use std::mem::ManuallyDrop;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    ID2D1DeviceContext, ID2D1RoundedRectangleGeometry, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1,
};
use windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL;

/// Colours, tokens and text direction of one frame, shared by the views of an Island.
#[derive(Clone, Copy)]
pub(crate) struct IslandPaint<'a> {
    pub(crate) surface: &'a GfxSurface,
    pub(crate) tokens: &'a DesignTokens,
    pub(crate) lang: glass_core::UiLang,
    pub(crate) rtl: bool,
    pub(crate) ts: f32,
    pub(crate) accent: D2D1_COLOR_F,
    pub(crate) fg_primary: D2D1_COLOR_F,
    pub(crate) fg_secondary: D2D1_COLOR_F,
    pub(crate) glass_idle: D2D1_COLOR_F,
    pub(crate) glass_hover: D2D1_COLOR_F,
    pub(crate) viz_start: D2D1_COLOR_F,
    pub(crate) viz_end: D2D1_COLOR_F,
}

/// One track making way for another, with the motion of the track banner.
pub(crate) struct TrackSwap {
    /// Title and second line on screen.
    shown: Option<(String, String)>,
    /// The lines being replaced, and how visible they were at that moment.
    prev: Option<(String, String, f32)>,
    text_mix: f32,
    /// The cover being replaced, under the new one while `art_mix` goes to 1.
    pub(crate) prev_art: Option<IconBitmap>,
    pub(crate) art_mix: f32,
    /// 1 when the lines travel to the left (next track), -1 to the right (previous one).
    pub(crate) dir: f32,
}

impl Default for TrackSwap {
    fn default() -> Self {
        Self {
            shown: None,
            prev: None,
            text_mix: 1.0,
            prev_art: None,
            art_mix: 1.0,
            dir: 1.0,
        }
    }
}

impl TrackSwap {
    /// Takes the track there is now. Another title starts the swap, new details do not.
    pub(crate) fn follow(&mut self, media: Option<&MediaTrackInfo>) {
        let next = media.filter(|m| m.has_track()).map(|m| {
            let several = glass_win_shell::media_source_count() > 1;
            (m.title.clone(), media_second_line(m, several))
        });
        self.follow_lines(next);
    }

    /// The same for a title with any second line. Returns `true` when a swap starts.
    pub(crate) fn follow_lines(&mut self, next: Option<(String, String)>) -> bool {
        if next == self.shown {
            return false;
        }
        let mut started = false;
        match (self.shown.take(), &next) {
            (Some((title, second)), Some(new)) if title != new.0 => {
                let visible = text_swap_alphas(self.text_mix).1;
                self.prev = Some((title, second, visible));
                self.text_mix = 0.0;
                started = true;
            }
            (Some(_), Some(_)) => {}
            _ => {
                self.prev = None;
                self.text_mix = 1.0;
            }
        }
        self.shown = next;
        started
    }

    /// How far the new text has come, 0 to 1: a pill that fits its text changes its width with it.
    pub(crate) fn text_travel(&self) -> f32 {
        glass_gfx::global_motion().travel(self.text_mix)
    }

    /// Puts the new cover into `slot`; the old one stays under it until it has faded in.
    pub(crate) fn set_cover(&mut self, slot: &mut Option<IconBitmap>, cover: Option<IconBitmap>) {
        self.prev_art = std::mem::replace(slot, cover);
        self.art_mix = 0.0;
    }

    /// The covers are gone, or belong to a device that is.
    pub(crate) fn drop_cover(&mut self) {
        self.prev_art = None;
        self.art_mix = 1.0;
    }

    pub(crate) fn is_moving(&self) -> bool {
        self.text_mix < 1.0 || self.art_mix < 1.0
    }

    /// Returns `true` while a frame is due, the last one of the swap included.
    pub(crate) fn step(&mut self, dt: f32) -> bool {
        if !self.is_moving() {
            return false;
        }
        let motion = glass_gfx::global_motion();
        let mix = |v| motion.crossfade(v, 1.0, dt, motion.emphasized_ms).0;
        self.text_mix = mix(self.text_mix);
        self.art_mix = mix(self.art_mix);
        if self.art_mix >= 1.0 {
            self.prev_art = None;
        }
        if self.text_mix >= 1.0 && self.prev.take().is_some() {
            self.dir = 1.0;
        }
        true
    }

    /// Draws the title and, if there is a place for it, the second line: size, weight, place and
    /// color of each.
    ///
    /// # Safety
    /// Call between `BeginDraw` and `EndDraw` of `surface`.
    pub(crate) unsafe fn draw_lines(
        &self,
        surface: &GfxSurface,
        rtl: bool,
        lines: &[(f32, FontWeight, D2D_RECT_F, D2D1_COLOR_F)],
    ) {
        let (Some(first), Some(last)) = (lines.first(), lines.last()) else {
            return;
        };
        let block = D2D_RECT_F {
            bottom: last.2.bottom,
            ..first.2
        };
        self.draw_with(surface, block, 1.0, |title, second, dx| {
            for (text, (size, weight, r, color)) in [title, second].into_iter().zip(lines) {
                let r = D2D_RECT_F {
                    left: r.left + dx,
                    right: r.right + dx,
                    ..*r
                };
                draw_text_solid(
                    surface,
                    text,
                    *size,
                    *weight,
                    TextAlign::Leading,
                    rtl,
                    r,
                    *color,
                );
            }
        });
    }

    /// Calls `draw` with the two texts and their shift for the leaving track, then for the coming
    /// one, each at its opacity.
    ///
    /// # Safety
    /// Call between `BeginDraw` and `EndDraw` of `surface`.
    pub(crate) unsafe fn draw_with(
        &self,
        surface: &GfxSurface,
        block: D2D_RECT_F,
        scale: f32,
        draw_texts: impl Fn(&str, &str, f32),
    ) {
        let Some((title, second)) = &self.shown else {
            return;
        };
        let draw = |title: &str, second: &str, dx: f32, opacity: f32| {
            if opacity <= 0.0 {
                return;
            }
            let _fade = surface.push_opacity_layer(opacity, block);
            draw_texts(title, second, dx);
        };
        let motion = glass_gfx::global_motion();
        let (leaving, coming) = text_swap_alphas(self.text_mix);
        let way = self.dir * SWAP_SLIDE_DIP * scale;
        let done = motion.travel(self.text_mix);
        if let Some((title, second, visible)) = &self.prev {
            let dx = if motion.enabled { -way * done } else { 0.0 };
            draw(title, second, dx, leaving * visible);
        }
        draw(title, second, way * (1.0 - done), coming);
    }
}

/// Clips drawing to a rounded mask until it is dropped.
pub(crate) struct LayerMaskGuard<'a> {
    ctx: &'a ID2D1DeviceContext,
    params: D2D1_LAYER_PARAMETERS1,
    active: bool,
}

impl<'a> LayerMaskGuard<'a> {
    /// # Safety
    /// `ctx` must be between `BeginDraw` and `EndDraw`.
    pub(crate) unsafe fn push(
        ctx: &'a ID2D1DeviceContext,
        content_bounds: D2D_RECT_F,
        mask: Option<ID2D1RoundedRectangleGeometry>,
        mask_transform: Matrix3x2,
        opacity: f32,
    ) -> Self {
        let mut guard = Self {
            ctx,
            params: D2D1_LAYER_PARAMETERS1 {
                contentBounds: content_bounds,
                geometricMask: ManuallyDrop::new(mask.map(Into::into)),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: mask_transform,
                opacity: opacity.clamp(0.0, 1.0),
                opacityBrush: ManuallyDrop::new(None),
                layerOptions: D2D1_LAYER_OPTIONS1_NONE,
            },
            active: true,
        };
        guard.ctx.PushLayer(&guard.params, None);
        guard.active = true;
        guard
    }
}

impl Drop for LayerMaskGuard<'_> {
    fn drop(&mut self) {
        // SAFETY: `PopLayer()` always executes before dropping `geometricMask` so the COM
        // mask pointer remains valid for the entire active layer scope.
        unsafe {
            if self.active {
                self.ctx.PopLayer();
            }
            ManuallyDrop::drop(&mut self.params.geometricMask);
            ManuallyDrop::drop(&mut self.params.opacityBrush);
        }
    }
}

/// Previous, play/pause and next in one row, each with its action, light and enabled state.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_compact_transport<A: Copy>(
    surface: &GfxSurface,
    hit_rects: &mut Vec<(D2D_RECT_F, A)>,
    buttons: [(A, ControlLight, bool); 3],
    start_x: f32,
    cy: f32,
    is_playing: bool,
    fg_primary: D2D1_COLOR_F,
    glass_hover: D2D1_COLOR_F,
    tokens: &DesignTokens,
) {
    for (i, (act, light, enabled)) in buttons.into_iter().enumerate() {
        let cx = start_x + 12.0 + 28.0 * i as f32;
        let br = D2D_RECT_F {
            left: cx - 12.0,
            top: cy - 12.0,
            right: cx + 12.0,
            bottom: cy + 12.0,
        };
        if enabled {
            let idle = color_with_alpha(glass_hover, 0.0);
            let drawn = light.draw_fill(surface, br, 12.0, idle, glass_hover, tokens, 1.0);
            light.draw_glint(surface, drawn, 12.0, tokens, 1.0);
        }
        let fg = if enabled {
            fg_primary
        } else {
            color_with_alpha(fg_primary, 0.34)
        };
        let _ = match i {
            0 => draw_vec_media_prev(surface, cx, cy, 10.5, fg),
            1 if is_playing => draw_vec_media_pause(surface, cx, cy, 10.5, fg),
            1 => draw_vec_media_play(surface, cx, cy, 10.5, fg),
            _ => draw_vec_media_next(surface, cx, cy, 10.5, fg),
        };
        if enabled {
            hit_rects.push((br, act));
        }
    }
}

pub(crate) fn fmt_mmss(secs: u32) -> String {
    let m = secs / 60;
    let s = secs % 60;
    format!("{m}:{s:02}")
}

#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn draw_text_solid(
    surface: &GfxSurface,
    text: &str,
    size: f32,
    weight: FontWeight,
    align: TextAlign,
    rtl: bool,
    rect: D2D_RECT_F,
    color: D2D1_COLOR_F,
) {
    if let (Ok(fmt), Ok(b)) = (
        surface.create_font_ex(size, weight, align, rtl),
        surface.get_or_create_brush(color),
    ) {
        let w: Vec<u16> = text.encode_utf16().collect();
        surface.d2d_ctx.DrawText(
            &w,
            &fmt,
            &rect,
            &b,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_another_title_starts_the_swap_and_it_comes_to_an_end() {
        let song = |title: &str, artist: &str| MediaTrackInfo {
            title: title.into(),
            artist: artist.into(),
            ..Default::default()
        };
        let mut swap = TrackSwap::default();
        swap.follow(Some(&song("One", "A")));
        assert!(!swap.is_moving(), "nothing to replace yet");
        swap.follow(Some(&song("One", "B")));
        assert!(!swap.is_moving(), "only the artist came later");

        swap.dir = -1.0;
        swap.follow(Some(&song("Two", "C")));
        assert_eq!(swap.prev, Some(("One".into(), "B".into(), 1.0)));
        let frames = (0..600).take_while(|_| swap.step(1.0 / 60.0)).count();
        assert!(frames > 1 && frames < 600);
        assert!(swap.prev.is_none() && !swap.is_moving());
        assert_eq!(swap.dir, 1.0, "the way back counts once");

        assert!(swap.follow_lines(Some(("Two and a half".into(), String::new()))));
        assert!(!swap.follow_lines(Some(("Two and a half".into(), "D".into()))));

        swap.follow(None);
        swap.follow(Some(&song("Three", "D")));
        assert!(!swap.is_moving(), "after silence the track is just there");
    }
}
