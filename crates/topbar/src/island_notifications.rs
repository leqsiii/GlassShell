//! The notification list inside the expanded Island (standalone and TopBar notch).
//!
//! It owns no notification data: every frame reads the bridge snapshot in place, the same one the
//! calendar's notification center shows. Only the scroll position and the read mark live here, so
//! a closed Island costs nothing.

use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use glass_core::spring::Spring;
use glass_core::{concentric_radius, UiLang, R_HERO, R_KEYCAP};
use glass_gfx::{
    color_with_alpha, draw_vec_close_x, ControlLight, DesignTokens, FontWeight, GfxSurface,
    TextAlign,
};
use glass_win_shell::{
    current_notification_bridge_status, with_notifications_snapshot, CapturedNotification,
    NotificationBridgeStatus,
};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ELLIPSE, D2D1_ROUNDED_RECT,
};

use crate::flyouts::{cal_notif_app_color, format_relative_notif_age};

/// List cards sit 16 DIP inside the Island shell.
const CARD_INSET: f32 = 16.0;
const HEADER_H: f32 = 24.0;
const HEADER_GAP: f32 = 8.0;
const ROW_H: f32 = 58.0;
const ROW_GAP: f32 = 6.0;
const ROW_PITCH: f32 = ROW_H + ROW_GAP;
const EMPTY_H: f32 = 64.0;
/// Half a row stays visible past the third one, which is what says "there is more".
const VISIBLE_ROWS: f32 = 3.5;
const BADGE: f32 = 28.0;
const DISMISS: f32 = 20.0;
/// Header of the expanded Island above the body, plus its bottom padding.
const CHROME_H: f32 = 70.0;

/// Arrival time of the newest notification the user has had on screen.
static SEEN_UNTIL: AtomicI64 = AtomicI64::new(0);

fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// What was already waiting when the shell started does not count as unread.
pub(crate) fn start_read_mark() {
    let _ = SEEN_UNTIL.compare_exchange(0, now_unix_secs(), Ordering::Relaxed, Ordering::Relaxed);
}

fn unread_since(items: &[CapturedNotification], seen_until: i64) -> usize {
    items
        .iter()
        .filter(|n| n.timestamp_unix_secs > seen_until)
        .count()
}

fn mark_seen(items: &[CapturedNotification]) {
    if let Some(newest) = items.iter().map(|n| n.timestamp_unix_secs).max() {
        SEEN_UNTIL.fetch_max(newest, Ordering::Relaxed);
    }
}

pub(crate) fn mark_all_seen() {
    with_notifications_snapshot(mark_seen);
}

pub(crate) fn unread_count() -> usize {
    let seen = SEEN_UNTIL.load(Ordering::Relaxed);
    with_notifications_snapshot(|items| unread_since(items, seen))
}

fn viewport_h(count: usize) -> f32 {
    if count == 0 {
        return EMPTY_H;
    }
    (count as f32).min(VISIBLE_ROWS) * ROW_PITCH - ROW_GAP
}

fn height_for(count: usize) -> f32 {
    CHROME_H + HEADER_H + HEADER_GAP + viewport_h(count)
}

/// Height of the expanded Island while it shows the list.
pub(crate) fn expanded_height() -> f32 {
    height_for(with_notifications_snapshot(<[_]>::len))
}

fn max_scroll(count: usize) -> f32 {
    if count == 0 {
        return 0.0;
    }
    (count as f32 * ROW_PITCH - ROW_GAP - viewport_h(count)).max(0.0)
}

/// Newlines and control characters would break a single-line row.
fn one_line(text: &str) -> String {
    text.split(|c: char| c.is_control() || c.is_whitespace())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InboxHit {
    Open(u32),
    Dismiss(u32),
    ClearAll,
}

pub(crate) struct InboxStyle<'a> {
    pub tokens: &'a DesignTokens,
    pub lang: UiLang,
    pub fg: D2D1_COLOR_F,
    pub fg_secondary: D2D1_COLOR_F,
    pub card: D2D1_COLOR_F,
    pub card_hover: D2D1_COLOR_F,
    pub light: &'a dyn Fn(InboxHit) -> ControlLight,
}

pub(crate) struct Inbox {
    pub scroll: Spring,
}

impl Default for Inbox {
    fn default() -> Self {
        start_read_mark();
        Self {
            scroll: Spring::new(0.0, glass_gfx::snappy_spring(true)),
        }
    }
}

impl Inbox {
    /// The list always opens on the newest entry.
    pub fn rewind(&mut self) {
        self.scroll.snap(0.0);
    }

    /// Moves by whole wheel notches (positive is up). `true` when the list has to move.
    pub fn scroll_notches(&mut self, notches: i32, animate: bool) -> bool {
        let max = max_scroll(with_notifications_snapshot(<[_]>::len));
        self.scroll_within(notches, max, animate)
    }

    fn scroll_within(&mut self, notches: i32, max: f32, animate: bool) -> bool {
        let target = (self.scroll.target - notches as f32 * ROW_PITCH).clamp(0.0, max);
        if (target - self.scroll.target).abs() < 0.5 {
            return false;
        }
        if animate {
            self.scroll.set_target(target);
        } else {
            self.scroll.snap(target);
        }
        true
    }

    /// Draws the list into `body` and returns its hit areas, later entries on top.
    pub fn draw(
        &mut self,
        surface: &GfxSurface,
        body: D2D_RECT_F,
        style: &InboxStyle,
    ) -> Vec<(D2D_RECT_F, InboxHit)> {
        with_notifications_snapshot(|items| {
            mark_seen(items);
            let max = max_scroll(items.len());
            if self.scroll.target > max {
                self.scroll.snap(max);
            }
            draw_list(surface, body, items, self.scroll.value, style)
        })
    }
}

pub(crate) fn text(
    surface: &GfxSurface,
    value: &str,
    size: f32,
    weight: FontWeight,
    align: TextAlign,
    rtl: bool,
    rect: D2D_RECT_F,
    color: D2D1_COLOR_F,
) {
    if let (Ok(font), Ok(brush)) = (
        surface.create_font_ex(size, weight, align, rtl),
        surface.get_or_create_brush(color),
    ) {
        surface.draw_text_single_line_centered_ellipsis(value, &font, rect, &brush);
    }
}

pub(crate) fn fill_round(surface: &GfxSurface, rect: D2D_RECT_F, radius: f32, color: D2D1_COLOR_F) {
    if let Ok(brush) = surface.get_or_create_brush(color) {
        // SAFETY: called between `BeginDraw` and `EndDraw` of this surface.
        unsafe {
            surface.d2d_ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect,
                    radiusX: radius,
                    radiusY: radius,
                },
                &brush,
            );
        }
    }
}

/// A span `[start, start + width]` measured from the leading edge of `frame`.
pub(crate) fn leading(frame: D2D_RECT_F, rtl: bool, start: f32, width: f32) -> (f32, f32) {
    if rtl {
        (frame.right - start - width, frame.right - start)
    } else {
        (frame.left + start, frame.left + start + width)
    }
}

pub(crate) fn rect(x: (f32, f32), top: f32, bottom: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: x.0,
        top,
        right: x.1,
        bottom,
    }
}

fn draw_list(
    surface: &GfxSurface,
    body: D2D_RECT_F,
    items: &[CapturedNotification],
    scroll: f32,
    style: &InboxStyle,
) -> Vec<(D2D_RECT_F, InboxHit)> {
    let mut hits = Vec::new();
    let rtl = style.lang.is_rtl();
    let type_scale = &style.tokens.typography;
    let width = body.right - body.left;
    let header_bottom = body.top + HEADER_H;

    let clear_w = if items.is_empty() { 0.0 } else { 108.0 };
    text(
        surface,
        style.lang.t("cal.notifications_title"),
        type_scale.body,
        FontWeight::SemiBold,
        TextAlign::Leading,
        rtl,
        rect(
            leading(body, rtl, 4.0, (width - clear_w - 12.0).max(1.0)),
            body.top,
            header_bottom,
        ),
        style.fg,
    );
    if !items.is_empty() {
        let pill = rect(
            leading(body, rtl, width - clear_w, clear_w),
            body.top,
            header_bottom,
        );
        let light = (style.light)(InboxHit::ClearAll);
        let drawn = light.draw_fill(
            surface,
            pill,
            HEADER_H * 0.5,
            style.card,
            style.card_hover,
            style.tokens,
            1.0,
        );
        light.draw_glint(surface, drawn, HEADER_H * 0.5, style.tokens, 1.0);
        text(
            surface,
            style.lang.t("widgets.clear_all"),
            type_scale.caption,
            FontWeight::SemiBold,
            TextAlign::Center,
            rtl,
            pill,
            style.fg,
        );
        hits.push((pill, InboxHit::ClearAll));
    }

    let view = D2D_RECT_F {
        left: body.left,
        top: header_bottom + HEADER_GAP,
        right: body.right,
        bottom: (header_bottom + HEADER_GAP + viewport_h(items.len())).min(body.bottom),
    };
    if items.is_empty() {
        let key = if current_notification_bridge_status() == NotificationBridgeStatus::Disabled {
            "cal.notifications_win_managed"
        } else {
            "widgets.notif_all_caught_up"
        };
        fill_round(
            surface,
            view,
            concentric_radius(R_HERO, CARD_INSET),
            style.card,
        );
        text(
            surface,
            style.lang.t(key),
            type_scale.body,
            FontWeight::Regular,
            TextAlign::Center,
            rtl,
            view,
            style.fg_secondary,
        );
        return hits;
    }

    let now = now_unix_secs();
    // SAFETY: balanced by `PopAxisAlignedClip` below; nothing in between returns early.
    unsafe {
        surface
            .d2d_ctx
            .PushAxisAlignedClip(&view, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    }
    for (index, item) in items.iter().enumerate() {
        let top = view.top + index as f32 * ROW_PITCH - scroll;
        let card = D2D_RECT_F {
            left: view.left,
            top,
            right: view.right,
            bottom: top + ROW_H,
        };
        if card.bottom <= view.top || card.top >= view.bottom {
            continue;
        }
        let dismiss = (style.light)(InboxHit::Dismiss(item.id));
        let open = (style.light)(InboxHit::Open(item.id));
        // The card stays lit while the pointer is on its close button.
        let lit = open.hover.max(dismiss.hover);
        let card_light = ControlLight {
            hover: lit,
            pressed: open.pressed,
        };
        let radius = concentric_radius(R_HERO, CARD_INSET);
        let drawn = card_light.draw_fill(
            surface,
            card,
            radius,
            style.card,
            style.card_hover,
            style.tokens,
            1.0,
        );
        open.draw_glint(surface, drawn, radius, style.tokens, 1.0);

        let badge = leading(card, rtl, 10.0, BADGE);
        let badge_cy = top + ROW_H * 0.5;
        if let Ok(brush) = surface.get_or_create_brush(cal_notif_app_color(&item.app_name)) {
            // SAFETY: called between `BeginDraw` and `EndDraw` of this surface.
            unsafe {
                surface.d2d_ctx.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F {
                            x: (badge.0 + badge.1) * 0.5,
                            y: badge_cy,
                        },
                        radiusX: BADGE * 0.5,
                        radiusY: BADGE * 0.5,
                    },
                    &brush,
                );
            }
        }
        let initial: String = item
            .app_name
            .chars()
            .next()
            .map(|c| c.to_uppercase().collect())
            .unwrap_or_default();
        text(
            surface,
            &initial,
            type_scale.body,
            FontWeight::Bold,
            TextAlign::Center,
            false,
            rect(badge, badge_cy - BADGE * 0.5, badge_cy + BADGE * 0.5),
            D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 1.0,
            },
        );

        let column = 10.0 + BADGE + 10.0;
        let room = (width - column - 10.0).max(1.0);
        let age_w = 40.0;
        text(
            surface,
            &one_line(&item.app_name),
            type_scale.caption,
            FontWeight::Regular,
            TextAlign::Leading,
            rtl,
            rect(
                leading(card, rtl, column, (room - age_w - DISMISS).max(1.0)),
                top + 5.0,
                top + 20.0,
            ),
            style.fg_secondary,
        );
        text(
            surface,
            &format_relative_notif_age(item.timestamp_unix_secs, now, style.lang),
            type_scale.caption,
            FontWeight::Regular,
            TextAlign::Trailing,
            rtl,
            rect(
                leading(card, rtl, width - 10.0 - DISMISS - age_w, age_w),
                top + 5.0,
                top + 20.0,
            ),
            style.fg_secondary,
        );
        let title = one_line(&item.title);
        let body_text = one_line(&item.body);
        text(
            surface,
            &title,
            type_scale.body,
            FontWeight::SemiBold,
            TextAlign::Leading,
            rtl,
            rect(leading(card, rtl, column, room), top + 21.0, top + 38.0),
            style.fg,
        );
        text(
            surface,
            &body_text,
            type_scale.secondary,
            FontWeight::Regular,
            TextAlign::Leading,
            rtl,
            rect(leading(card, rtl, column, room), top + 38.0, top + 54.0),
            style.fg_secondary,
        );

        let close = rect(
            leading(card, rtl, width - 6.0 - DISMISS, DISMISS),
            top + 3.0,
            top + 3.0 + DISMISS,
        );
        if lit > 0.0 {
            let clear = color_with_alpha(style.card_hover, 0.0);
            let drawn = dismiss.draw_fill(
                surface,
                close,
                R_KEYCAP,
                clear,
                style.card_hover,
                style.tokens,
                1.0,
            );
            dismiss.draw_glint(surface, drawn, R_KEYCAP, style.tokens, 1.0);
            if let Err(e) = draw_vec_close_x(
                surface,
                (close.left + close.right) * 0.5,
                (close.top + close.bottom) * 0.5,
                9.0,
                style.fg,
            ) {
                glass_core::logging::log_msg(
                    glass_core::LogLevel::Debug,
                    "island",
                    &format!("close glyph failed: {e}"),
                );
            }
        }

        // Only the part of a row inside the viewport can be clicked.
        let clip = |r: D2D_RECT_F| D2D_RECT_F {
            top: r.top.max(view.top),
            bottom: r.bottom.min(view.bottom),
            ..r
        };
        let (open, close) = (clip(card), clip(close));
        hits.push((open, InboxHit::Open(item.id)));
        if close.bottom > close.top {
            hits.push((close, InboxHit::Dismiss(item.id)));
        }
    }
    // SAFETY: pops the clip pushed above.
    unsafe { surface.d2d_ctx.PopAxisAlignedClip() };
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(id: u32, at: i64) -> CapturedNotification {
        CapturedNotification {
            id,
            app_name: "Почта".into(),
            aumid: String::new(),
            category: glass_win_shell::NotificationCategory::General,
            title: "Привет 👋".into(),
            body: String::new(),
            timestamp_unix_secs: at,
            thumbnail_rgba: None,
            launch_arg: None,
            needs_native: false,
        }
    }

    #[test]
    fn unread_counts_only_what_arrived_after_the_list_was_last_seen() {
        let items = [note(3, 300), note(2, 200), note(1, 100)];
        assert_eq!(unread_since(&items, 0), 3);
        assert_eq!(unread_since(&items, 200), 1);
        assert_eq!(unread_since(&items, 300), 0);
        assert_eq!(unread_since(&[], 0), 0);
    }

    #[test]
    fn an_empty_or_cleared_list_is_compact_and_does_not_scroll() {
        assert_eq!(height_for(0), CHROME_H + HEADER_H + HEADER_GAP + EMPTY_H);
        assert_eq!(max_scroll(0), 0.0);
        let mut inbox = Inbox::default();
        assert!(!inbox.scroll_within(-1, max_scroll(0), false));
    }

    #[test]
    fn the_list_grows_to_a_cap_and_scrolls_to_the_last_row() {
        assert!(height_for(1) < height_for(2));
        assert_eq!(height_for(4), height_for(32));
        let with_notice = height_for(32) + crate::island_notice::NOTICE_H;
        assert!(with_notice <= crate::notch_island::NOTCH_MAX_EXT_DIP);
        let max = max_scroll(32);
        let mut inbox = Inbox::default();
        assert!(inbox.scroll_within(-100, max, false));
        assert_eq!(inbox.scroll.value, max);
        assert!(!inbox.scroll_within(-1, max, false));
        assert!(inbox.scroll_within(1, max, false));
        assert_eq!(inbox.scroll.value, max - ROW_PITCH);
        inbox.rewind();
        assert_eq!(inbox.scroll.value, 0.0);
    }

    #[test]
    fn toast_text_is_flattened_to_one_line_and_keeps_unicode() {
        assert_eq!(one_line("  Привет\r\n\tмир 👨‍👩‍👧  "), "Привет мир 👨‍👩‍👧");
    }
}
