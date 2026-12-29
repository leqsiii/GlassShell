//! A strip inside the open Island: what has just come in, on any page and over the lyrics.
//!
//! The Island grows by the strip on its free side, so nothing under the pointer moves.

use crate::island_common::{draw_text_solid, IslandPaint};
use crate::island_tabs::TabState;
use crate::notch_island::NotchHitAction;
use glass_core::Spring;
use glass_gfx::{
    color_with_alpha, draw_device_glyph, draw_vec_battery_glyph, draw_vec_bell, draw_vec_close_x,
    draw_vec_speaker, draw_vec_sun, FontWeight, TextAlign,
};
use glass_powertools::{
    draw_status_icon, IslandBluetoothCard, IslandLevelCard, IslandNote, IslandNoteQueue,
    IslandPowerCard, IslandToast,
};
use std::time::{Duration, Instant};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

const CARD_H: f32 = 44.0;
const GAP: f32 = 8.0;
/// What the strip adds to the open Island.
pub(crate) const NOTICE_H: f32 = CARD_H + GAP;
const GLYPH: f32 = 16.0;
const CLOSE: f32 = 28.0;
/// How much longer a strip stays once the pointer has left it.
const HELD_FOR: Duration = Duration::from_millis(900);

pub(crate) enum Notice {
    App(IslandNote),
    Message(IslandToast),
    Device(IslandBluetoothCard),
    Power(IslandPowerCard),
    Level(IslandLevelCard),
}

pub(crate) struct NoticeStrip {
    /// Kept while the strip closes, so it does not go blank.
    shown: Option<Notice>,
    until: Option<Instant>,
    reveal: Spring,
}

impl Default for NoticeStrip {
    fn default() -> Self {
        Self {
            shown: None,
            until: None,
            reveal: Spring::new(0.0, glass_gfx::morph_spring(true)),
        }
    }
}

impl NoticeStrip {
    /// Shows a status at once. An app notification it interrupts comes back after it.
    pub(crate) fn show(&mut self, notice: Notice, stay: Duration, notes: &mut IslandNoteQueue) {
        if self.until.is_some() {
            if let Some(Notice::App(note)) = self.shown.take() {
                notes.resume_later(note);
            }
        }
        self.shown = Some(notice);
        self.until = Some(Instant::now() + stay);
        self.reveal.config = glass_gfx::morph_spring(true);
        self.reveal.set_target(1.0);
    }

    pub(crate) fn hide(&mut self) {
        self.until = None;
        self.reveal.set_target(0.0);
    }

    /// The Island has closed.
    pub(crate) fn clear(&mut self) {
        self.shown = None;
        self.until = None;
        self.reveal.snap(0.0);
    }

    /// The notification list is open: it shows all of them.
    pub(crate) fn hide_app(&mut self) {
        if matches!(self.shown, Some(Notice::App(_))) {
            self.hide();
        }
    }

    /// Moves on when the time is over. `true` when the Island has to change its size or repaint.
    pub(crate) fn advance(
        &mut self,
        held: bool,
        stay: Duration,
        notes: &mut IslandNoteQueue,
    ) -> bool {
        let now = Instant::now();
        if self.until.is_some_and(|until| now < until) {
            return false;
        }
        if held && self.until.is_some() {
            self.until = Some(now + HELD_FOR);
            return false;
        }
        if let Some(note) = notes.pop() {
            self.until = None;
            let stay = notes.dwell(stay);
            self.show(Notice::App(note), stay, notes);
            return true;
        }
        let was_shown = self.until.is_some();
        if was_shown {
            self.hide();
        }
        was_shown
    }

    /// When `advance` has something to do.
    pub(crate) fn deadline(&self, notes: &IslandNoteQueue) -> Option<Instant> {
        self.until
            .or_else(|| (!notes.is_empty()).then(Instant::now))
    }

    /// Another notification waits: the one on screen makes way sooner.
    pub(crate) fn hurry(&mut self, stay: Duration) {
        let soon = Instant::now() + stay;
        self.until = self.until.map(|until| until.min(soon));
    }

    /// The app notification on screen.
    pub(crate) fn note_id(&self) -> Option<u32> {
        match &self.shown {
            Some(Notice::App(note)) => Some(note.id),
            _ => None,
        }
    }

    /// Height of the open Island with the strip.
    pub(crate) fn grown(&self, height: f32) -> f32 {
        if self.until.is_some() {
            height + NOTICE_H
        } else {
            height
        }
    }

    pub(crate) fn snap(&mut self) {
        self.reveal.snap(self.reveal.target);
    }

    pub(crate) fn step(&mut self, dt: f32) -> bool {
        self.reveal.step(dt)
    }

    /// Splits the Island into the part for the page and the strip under it, or over it when the
    /// Island grows upwards.
    pub(crate) fn split(&self, content: D2D_RECT_F, over: bool) -> (D2D_RECT_F, D2D_RECT_F) {
        let room = NOTICE_H * self.reveal.value.clamp(0.0, 1.0);
        if over {
            let top = content.top + room;
            let strip = D2D_RECT_F {
                top: top - GAP - CARD_H,
                bottom: top - GAP,
                ..content
            };
            (D2D_RECT_F { top, ..content }, strip)
        } else {
            let bottom = content.bottom - room;
            let strip = D2D_RECT_F {
                top: bottom + GAP,
                bottom: bottom + GAP + CARD_H,
                ..content
            };
            (D2D_RECT_F { bottom, ..content }, strip)
        }
    }

    /// # Safety
    /// Call between `BeginDraw` and `EndDraw` of `paint.surface`.
    pub(crate) unsafe fn draw(
        &self,
        paint: &IslandPaint,
        strip: D2D_RECT_F,
        notes: &IslandNoteQueue,
        state: &TabState,
        hits: &mut Vec<(D2D_RECT_F, NotchHitAction)>,
    ) {
        let seen = self.reveal.value.clamp(0.0, 1.0);
        let Some(notice) = self.shown.as_ref().filter(|_| seen > 0.01) else {
            return;
        };
        let IslandPaint {
            surface,
            tokens,
            lang,
            rtl,
            accent,
            fg_primary,
            fg_secondary,
            ..
        } = *paint;
        let _opacity = surface.push_opacity_layer(seen, strip);
        let radius = tokens.radii.control;
        // Only a notification can be opened.
        let light = match notice {
            Notice::App(_) => (state.light)(NotchHitAction::OpenNotice),
            _ => Default::default(),
        };
        light.draw_fill(
            surface,
            strip,
            radius,
            paint.glass_idle,
            paint.glass_hover,
            tokens,
            1.0,
        );
        light.draw_glint(surface, strip, radius, tokens, 1.0);

        // Laid out from the leading edge and mirrored for right-to-left languages.
        let side = |from: f32, to: f32| {
            if rtl {
                (strip.right - to, strip.right - from)
            } else {
                (strip.left + from, strip.left + to)
            }
        };
        let width = strip.right - strip.left;
        let cy = (strip.top + strip.bottom) * 0.5;
        let glyph_x = {
            let (left, right) = side(12.0, 12.0 + GLYPH);
            (left + right) * 0.5
        };
        let glyph = match notice {
            Notice::App(_) => draw_vec_bell(surface, glyph_x, cy, GLYPH, accent),
            Notice::Message(toast) => {
                draw_status_icon(
                    surface,
                    toast.kind,
                    (glyph_x, cy),
                    GLYPH,
                    accent,
                    &toast.title,
                );
                Ok(())
            }
            Notice::Device(card) => {
                let color = if card.connected { accent } else { fg_secondary };
                draw_device_glyph(surface, glyph_x, cy, GLYPH, color, card.glyph)
            }
            Notice::Power(card) => {
                let color = if card.ac_online || card.charging {
                    tokens.success
                } else {
                    tokens.warning
                };
                draw_vec_battery_glyph(surface, glyph_x, cy, GLYPH, color)
            }
            Notice::Level(card) if card.is_brightness => {
                draw_vec_sun(surface, glyph_x, cy, GLYPH, accent)
            }
            Notice::Level(card) => {
                draw_vec_speaker(surface, glyph_x, cy, GLYPH, accent, card.muted)
            }
        };
        if let Err(e) = glyph {
            glass_core::logging::log_msg(
                glass_core::LogLevel::Debug,
                "island",
                &format!("notice glyph failed: {e}"),
            );
        }

        let (first, second) = match notice {
            Notice::App(note) => {
                let app = notes.header(&note.app_name);
                if note.title.is_empty() || note.title == note.app_name {
                    (app, note.body.clone())
                } else {
                    (format!("{app} · {}", note.title), note.body.clone())
                }
            }
            Notice::Message(toast) => (toast.title.clone(), toast.subtitle.clone()),
            Notice::Device(card) => {
                let status = lang.t(if card.connected {
                    "bt.connected"
                } else {
                    "bt.disconnected"
                });
                let second = match card.battery_pct {
                    Some(level) => format!("{status} · {level}%"),
                    None => status.to_string(),
                };
                (card.name.clone(), second)
            }
            Notice::Power(card) => {
                let key = if card.charging || card.ac_online {
                    "island.charging"
                } else {
                    "island.on_battery"
                };
                (
                    format!("{} · {}%", lang.t(key), card.battery_pct),
                    String::new(),
                )
            }
            Notice::Level(card) => {
                let level = if card.muted { 0.0 } else { card.level };
                let percent = (level.clamp(0.0, 1.0) * 100.0).round();
                let text = if card.label.contains('%') {
                    card.label.clone()
                } else {
                    format!("{} · {percent}%", card.label)
                };
                (text, String::new())
            }
        };
        let (left, right) = side(20.0 + GLYPH, width - CLOSE - 8.0);
        let row = |top: f32, bottom: f32| D2D_RECT_F {
            left,
            top: strip.top + top,
            right,
            bottom: strip.top + bottom,
        };
        // A message of several lines would push itself out of its row.
        let one_line = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
        let text = |value: &str, size: f32, weight, rect, color| {
            draw_text_solid(
                surface,
                &one_line(value),
                size,
                weight,
                TextAlign::Leading,
                rtl,
                rect,
                color,
            );
        };
        let title_size = (glass_core::T_SECONDARY * paint.ts).min(13.5);
        if second.trim().is_empty() {
            text(
                &first,
                title_size,
                FontWeight::SemiBold,
                row(0.0, CARD_H),
                fg_primary,
            );
        } else {
            text(
                &first,
                title_size,
                FontWeight::SemiBold,
                row(4.0, 23.0),
                fg_primary,
            );
            text(
                &second,
                (glass_core::T_CAPTION * paint.ts).min(12.5),
                FontWeight::Regular,
                row(22.0, 40.0),
                fg_secondary,
            );
        }

        let (left, right) = side(width - CLOSE - 4.0, width - 4.0);
        let close = D2D_RECT_F {
            left,
            top: cy - CLOSE * 0.5,
            right,
            bottom: cy + CLOSE * 0.5,
        };
        let light = (state.light)(NotchHitAction::DismissNotice);
        light.draw_fill(
            surface,
            close,
            CLOSE * 0.5,
            color_with_alpha(paint.glass_hover, 0.0),
            paint.glass_hover,
            tokens,
            1.0,
        );
        if let Err(e) = draw_vec_close_x(surface, (left + right) * 0.5, cy, 10.0, fg_secondary) {
            glass_core::logging::log_msg(
                glass_core::LogLevel::Debug,
                "island",
                &format!("notice close glyph failed: {e}"),
            );
        }
        // A strip that is leaving takes no clicks.
        if self.until.is_some() {
            let whole = match notice {
                Notice::App(_) => NotchHitAction::OpenNotice,
                _ => NotchHitAction::DismissNotice,
            };
            hits.push((strip, whole));
            hits.push((close, NotchHitAction::DismissNotice));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STAY: Duration = Duration::from_secs(60);

    fn note(id: u32) -> IslandNote {
        IslandNote {
            id,
            app_name: "App".into(),
            title: String::new(),
            body: String::new(),
        }
    }

    #[test]
    fn a_status_interrupts_a_notification_which_then_comes_back() {
        let mut notes = IslandNoteQueue::default();
        let mut strip = NoticeStrip::default();
        assert!(!strip.advance(false, STAY, &mut notes));
        notes.push(note(1));
        assert!(strip.advance(false, STAY, &mut notes));
        assert_eq!(strip.note_id(), Some(1));
        assert!(strip.grown(200.0) > 200.0);

        let copied = IslandToast {
            kind: glass_powertools::StatusEventKind::Clipboard,
            title: "Copied".into(),
            subtitle: String::new(),
        };
        strip.show(Notice::Message(copied), Duration::ZERO, &mut notes);
        assert_eq!(strip.note_id(), None);
        assert!(
            !strip.advance(true, STAY, &mut notes),
            "the pointer holds it"
        );
        strip.hurry(Duration::ZERO);
        assert!(strip.advance(false, STAY, &mut notes));
        assert_eq!(strip.note_id(), Some(1));

        strip.hurry(Duration::ZERO);
        assert!(strip.advance(false, STAY, &mut notes));
        assert_eq!(strip.grown(200.0), 200.0);
        assert!(strip.deadline(&notes).is_none(), "nothing left to wake for");
    }
}
