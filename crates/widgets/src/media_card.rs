//! Now Playing widget. Spec: `docs/design/WIDGETS.md`; places: [`media_card_layout`].

use crate::renderer::{
    draw_media_bars, draw_media_glow, draw_text_str, get_or_create_rounded_rect_geom, media_accent,
    CardLayer, WidgetFonts, WidgetRenderContext,
};
use crate::state::{
    media_card_layout, media_lyrics_page, widget_lyrics_rect, MediaCardLayout, WidgetHitAction,
};
use glass_core::WidgetSize;
use glass_gfx::{
    color_with_alpha, draw_lyrics, draw_specular_rim, draw_vec_media_next, draw_vec_media_pause,
    draw_vec_media_play, draw_vec_media_prev, draw_vec_music_note, draw_vec_repeat,
    draw_vec_shuffle, FontWeight, GfxSurface, LyricsStyle, TextAlign,
};
use glass_win_shell::{
    format_media_duration, lyrics_for, LyricsState, MediaRepeatMode, MediaTrackInfo,
};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ELLIPSE, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
    D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1, D2D1_ROUNDED_RECT,
};

pub(crate) unsafe fn draw_media_widget(
    surface: &GfxSurface,
    rc: &WidgetRenderContext<'_>,
    fonts: &WidgetFonts,
    a: f32,
) {
    let t = rc.tokens;
    let (w, h) = (rc.width, rc.height);
    let rtl = rc.lang.is_rtl();
    let mut l = media_card_layout(rc.instance.size, w, h);
    if rtl && !l.centered {
        for r in [&mut l.art, &mut l.title, &mut l.artist] {
            (r.left, r.right) = (w - r.right, w - r.left);
        }
        if let Some(r) = l.album.as_mut() {
            (r.left, r.right) = (w - r.right, w - r.left);
        }
        if let Some((r, _)) = l.viz.as_mut() {
            // Only the bars that sit beside the title change sides.
            (r.left, r.right) = (w - r.right, w - r.left);
        }
    }
    let track = rc.media.filter(|m| m.has_track());
    let tall = matches!(
        rc.instance.size,
        WidgetSize::MediumVertical | WidgetSize::Large | WidgetSize::ExtraLarge
    );
    if track.is_none() && tall {
        // Cover and message stand in the middle of the card.
        let down = ((h - (l.title.bottom - l.art.top)) * 0.5 - l.art.top).max(0.0);
        for r in [&mut l.art, &mut l.title] {
            r.top += down;
            r.bottom += down;
        }
    }
    let ink = color_with_alpha(t.text, a);
    let soft = color_with_alpha(t.text_secondary, a);
    if matches!(rc.layer, CardLayer::All) {
        draw_media_glow(surface, rc, a);
    }
    if let Some(m) = track.filter(|_| rc.instance.media_lyrics && rc.instance.has_lyrics_view()) {
        draw_lyrics_page(surface, rc, fonts, m, a);
        return;
    }
    draw_cover(surface, rc, &l, a);

    let Some(m) = track else {
        // Nothing is playing: say so once, in the place of the title.
        draw_text_str(
            surface,
            rc.lang.t("widgets.no_media"),
            if l.centered {
                &fonts.body_center
            } else {
                &fonts.body
            },
            l.title,
            soft,
        );
        return;
    };

    let title = if m.title.trim().is_empty() {
        m.pretty_source_app()
    } else {
        m.title.clone()
    };
    let artist = if m.artist.trim().is_empty() {
        m.pretty_source_app()
    } else {
        m.artist.clone()
    };
    let (title_font, artist_font) = if l.centered {
        (&fonts.title_center, &fonts.body_center)
    } else {
        (&fonts.title, &fonts.body)
    };
    draw_text_str(surface, &title, title_font, l.title, ink);
    draw_text_str(surface, &artist, artist_font, l.artist, soft);
    if let Some(r) = l.album {
        let album = m.album.trim();
        if !album.is_empty() && album != artist {
            draw_text_str(surface, album, &fonts.body, r, soft);
        }
    }

    if rc.media_viz_enabled {
        if let Some((area, bars)) = l.viz {
            match rc.layer {
                CardLayer::Content(slot) => slot.set(Some((area, bars))),
                _ => draw_media_bars(surface, rc, area, bars, a),
            }
        }
    }

    draw_progress(surface, rc, fonts, &l, a);

    // Transport: glyphs on their own, a circle only under the pointer.
    let button = |(cx, cy): (f32, f32), rad: f32, action: WidgetHitAction, enabled: bool| {
        let pressed = enabled && rc.pressed_action == Some(action);
        if enabled && (pressed || rc.hovered_action == Some(action)) {
            let fill = if pressed {
                t.control_pressed
            } else {
                t.surface_hover
            };
            fill_circle(surface, cx, cy, rad, color_with_alpha(fill, a));
        }
        color_with_alpha(t.text, if enabled { a } else { a * 0.3 })
    };
    let shrink = |action: WidgetHitAction| {
        if rc.pressed_action == Some(action) {
            0.9
        } else {
            1.0
        }
    };
    let side = l.side_r * 0.9;
    let c = button(l.prev, l.side_r, WidgetHitAction::MediaPrev, m.prev_enabled);
    let _ = draw_vec_media_prev(
        surface,
        l.prev.0,
        l.prev.1,
        side * shrink(WidgetHitAction::MediaPrev),
        c,
    );
    let c = button(
        l.play,
        l.play_r,
        WidgetHitAction::MediaPlayPause,
        m.play_pause_enabled,
    );
    let glyph = l.play_r * 1.05 * shrink(WidgetHitAction::MediaPlayPause);
    if m.is_playing {
        let _ = draw_vec_media_pause(surface, l.play.0, l.play.1, glyph, c);
    } else {
        let _ = draw_vec_media_play(surface, l.play.0 + 1.0, l.play.1, glyph, c);
    }
    let c = button(l.next, l.side_r, WidgetHitAction::MediaNext, m.next_enabled);
    let _ = draw_vec_media_next(
        surface,
        l.next.0,
        l.next.1,
        side * shrink(WidgetHitAction::MediaNext),
        c,
    );

    let Some((shuffle, repeat)) = l.modes else {
        return;
    };
    let accent = color_with_alpha(media_accent(rc), a);
    if m.shuffle_supported {
        let c = button(shuffle, l.side_r, WidgetHitAction::MediaShuffle, true);
        let c = if m.is_shuffle { accent } else { c };
        let _ = draw_vec_shuffle(surface, shuffle.0, shuffle.1, side, c);
        if m.is_shuffle {
            fill_circle(surface, shuffle.0, shuffle.1 + l.side_r, 2.0, accent);
        }
    }
    if m.repeat_supported {
        let c = button(repeat, l.side_r, WidgetHitAction::MediaRepeat, true);
        let on = m.repeat_mode != MediaRepeatMode::None;
        let _ = draw_vec_repeat(
            surface,
            repeat.0,
            repeat.1,
            side,
            if on { accent } else { c },
        );
        if m.repeat_mode == MediaRepeatMode::Track {
            draw_text_str(
                surface,
                "1",
                &fonts.micro_center,
                D2D_RECT_F {
                    left: repeat.0 - 8.0,
                    top: repeat.1 + l.side_r - 7.0,
                    right: repeat.0 + 8.0,
                    bottom: repeat.1 + l.side_r + 8.0,
                },
                accent,
            );
        } else if on {
            fill_circle(surface, repeat.0, repeat.1 + l.side_r, 2.0, accent);
        }
    }
}

/// Progress bar with its times. The knob shows only under the pointer and while dragging.
unsafe fn draw_progress(
    surface: &GfxSurface,
    rc: &WidgetRenderContext<'_>,
    fonts: &WidgetFonts,
    l: &MediaCardLayout,
    a: f32,
) {
    let Some(m) = rc.media else {
        return;
    };
    let t = rc.tokens;
    let seekable = m.seek_enabled && m.duration_secs > 0;
    let engaged = seekable
        && (rc.media_seeking
            || rc.hovered_action == Some(WidgetHitAction::MediaSeek)
            || rc.pressed_action == Some(WidgetHitAction::MediaSeek));
    let frac = if m.is_live {
        1.0
    } else if m.duration_secs > 0 {
        (rc.media_position_secs / m.duration_secs as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let grow = if engaged { 1.0 } else { 0.0 };
    let mut bar = l.track;
    bar.top -= grow;
    bar.bottom += grow;
    fill_capsule(surface, bar, color_with_alpha(t.text, 0.18 * a));
    let x = bar.left + (bar.right - bar.left) * frac;
    let fill = color_with_alpha(t.text, if engaged { a } else { 0.82 * a });
    if x > bar.left + 0.5 {
        // Never narrower than it is tall, so the start stays round.
        let right = x.max(bar.left + (bar.bottom - bar.top));
        fill_capsule(surface, D2D_RECT_F { right, ..bar }, fill);
    }
    if engaged {
        fill_circle(surface, x, (bar.top + bar.bottom) * 0.5, 6.0, fill);
    }

    let Some(row) = l.times else {
        return;
    };
    let soft = color_with_alpha(t.text_secondary, a);
    if m.is_live {
        draw_text_str(surface, rc.lang.t("media.live"), &fonts.sub, row, soft);
        return;
    }
    if m.duration_secs == 0 {
        return;
    }
    let size = glass_core::T_CAPTION * t.text_scale.clamp(0.85, 1.25);
    let time = |text: &str, align| {
        surface.draw_tabular_line(text, size, FontWeight::Medium, align, false, row, soft);
    };
    let pos = rc.media_position_secs.round().max(0.0) as u32;
    let pos = pos.min(m.duration_secs);
    time(&format_media_duration(pos), TextAlign::Leading);
    let left = format!("−{}", format_media_duration(m.duration_secs - pos));
    time(&left, TextAlign::Trailing);
}

/// The lyrics in place of the player: cover, titles and the words.
///
/// # Safety
/// Inside the caller's frame, like every other part of the card.
unsafe fn draw_lyrics_page(
    surface: &GfxSurface,
    rc: &WidgetRenderContext<'_>,
    fonts: &WidgetFonts,
    m: &MediaTrackInfo,
    a: f32,
) {
    let t = rc.tokens;
    let w = rc.width;
    let mut page = media_lyrics_page(w, rc.height);
    if rc.lang.is_rtl() {
        for r in [&mut page.art, &mut page.title, &mut page.artist] {
            (r.left, r.right) = (w - r.right, w - r.left);
        }
    }
    if rc.hovered {
        // The lyrics button and the gear stand over the end of the title.
        page.title.right = page
            .title
            .right
            .min(widget_lyrics_rect(rc.instance, w).left - 4.0);
    }
    let size = page.art.right - page.art.left;
    let header = MediaCardLayout {
        art: page.art,
        art_radius: size * 0.2,
        ..media_card_layout(rc.instance.size, w, rc.height)
    };
    draw_cover(surface, rc, &header, a);
    let title = if m.title.trim().is_empty() {
        m.pretty_source_app()
    } else {
        m.title.clone()
    };
    let ink = color_with_alpha(t.text, a);
    draw_text_str(surface, &title, &fonts.body, page.title, ink);
    let soft = color_with_alpha(t.text_secondary, a);
    draw_text_str(surface, &m.artist, &fonts.body, page.artist, soft);
    draw_lyrics_panel(surface, rc, fonts, m, page.panel, a);
}

/// # Safety
/// Inside the caller's frame, like every other part of the card.
unsafe fn draw_lyrics_panel(
    surface: &GfxSurface,
    rc: &WidgetRenderContext<'_>,
    fonts: &WidgetFonts,
    m: &MediaTrackInfo,
    panel: D2D_RECT_F,
    a: f32,
) {
    let t = rc.tokens;
    let soft = color_with_alpha(t.text_secondary, a);
    let state = lyrics_for(&m.source_app, &m.artist, &m.title, m.duration_secs);
    if let LyricsState::Found(lines) = &state {
        // The manager arms the timer for the next change itself.
        draw_lyrics(
            surface,
            panel,
            lines,
            (rc.media_position_secs.max(0.0) * 1000.0) as u32,
            LyricsStyle {
                current: color_with_alpha(t.text, a),
                dim: soft,
                text_scale: t.text_scale,
                motion: t.motion.enabled,
                prefs: rc.lyrics,
                browse: None,
                hovered: None,
            },
            &mut Vec::new(),
        );
    }
    let Some(message) = state.message_key() else {
        return;
    };
    let middle = (panel.top + panel.bottom) * 0.5;
    draw_text_str(
        surface,
        rc.lang.t(message),
        &fonts.body_center,
        D2D_RECT_F {
            top: middle - 10.0,
            bottom: middle + 10.0,
            ..panel
        },
        soft,
    );
}

unsafe fn draw_cover(
    surface: &GfxSurface,
    rc: &WidgetRenderContext<'_>,
    l: &MediaCardLayout,
    a: f32,
) {
    let t = rc.tokens;
    let ctx = &surface.d2d_ctx;
    let art = l.art;
    let rounded = D2D1_ROUNDED_RECT {
        rect: art,
        radiusX: l.art_radius,
        radiusY: l.art_radius,
    };
    let Some(bmp) = rc.media_art else {
        let well = t.frosted(color_with_alpha(t.text, 0.08 * a), false, a);
        if let Ok(b) = surface.get_or_create_brush(well) {
            ctx.FillRoundedRectangle(&rounded, &b);
        }
        let _ = draw_vec_music_note(
            surface,
            (art.left + art.right) * 0.5,
            (art.top + art.bottom) * 0.5,
            (art.right - art.left) * 0.4,
            color_with_alpha(t.text_secondary, a),
        );
        return;
    };
    let Some(mask) = get_or_create_rounded_rect_geom(surface, rounded) else {
        return;
    };
    let mut layer = D2D1_LAYER_PARAMETERS1 {
        contentBounds: art,
        geometricMask: std::mem::ManuallyDrop::new(Some(mask.into())),
        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
        maskTransform: Matrix3x2::identity(),
        opacity: a,
        opacityBrush: std::mem::ManuallyDrop::new(None),
        layerOptions: D2D1_LAYER_OPTIONS1_NONE,
    };
    ctx.PushLayer(&layer, None);
    // Crop to fill the square.
    let (bw, bh) = (bmp.width.max(1) as f32, bmp.height.max(1) as f32);
    let edge = bw.min(bh);
    let src = D2D_RECT_F {
        left: (bw - edge) * 0.5,
        top: (bh - edge) * 0.5,
        right: (bw + edge) * 0.5,
        bottom: (bh + edge) * 0.5,
    };
    ctx.DrawBitmap(
        &bmp.bitmap,
        Some(&art),
        1.0,
        D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
        Some(&src),
        None,
    );
    ctx.PopLayer();
    std::mem::ManuallyDrop::drop(&mut layer.geometricMask);
    draw_specular_rim(surface, art, l.art_radius, t, 0.55 * a);
}

unsafe fn fill_circle(surface: &GfxSurface, x: f32, y: f32, radius: f32, color: D2D1_COLOR_F) {
    if let Ok(b) = surface.get_or_create_brush(color) {
        surface.d2d_ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x, y },
                radiusX: radius,
                radiusY: radius,
            },
            &b,
        );
    }
}

unsafe fn fill_capsule(surface: &GfxSurface, rect: D2D_RECT_F, color: D2D1_COLOR_F) {
    let radius = (rect.bottom - rect.top) * 0.5;
    if let Ok(b) = surface.get_or_create_brush(color) {
        surface.d2d_ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect,
                radiusX: radius,
                radiusY: radius,
            },
            &b,
        );
    }
}
