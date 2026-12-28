//! Drawing shared by the TopBar notch and the standalone Glass Island.

use glass_gfx::{
    color_with_alpha, draw_vec_media_next, draw_vec_media_pause, draw_vec_media_play,
    draw_vec_media_prev, ControlLight, DesignTokens, FontWeight, GfxSurface, TextAlign,
};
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
