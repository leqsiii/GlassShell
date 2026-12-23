//! Notifications widget. Spec: `docs/design/WIDGETS.md`; places: [`notification_rows`].

use crate::renderer::{draw_text_str, WidgetFonts, WidgetRenderContext};
use crate::state::{
    collect_notification_items, notification_clear_rect, notification_dismiss_rect,
    notification_rows, widget_action_rects_ex, NotificationCardItem, WidgetHitAction,
};
use glass_gfx::{color_with_alpha, draw_vec_close_x, GfxSurface};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{D2D1_ELLIPSE, D2D1_ROUNDED_RECT};

pub(crate) unsafe fn draw_notifications_widget(
    surface: &GfxSurface,
    rc: &WidgetRenderContext<'_>,
    fonts: &WidgetFonts,
    a: f32,
) {
    let t = rc.tokens;
    let (w, h) = (rc.width, rc.height);
    let ink = color_with_alpha(t.text, a);
    let soft = color_with_alpha(t.text_secondary, a);
    let items: Vec<NotificationCardItem> = collect_notification_items(
        rc.instance,
        rc.lang,
        rc.battery,
        rc.weather,
        rc.weather_city,
        rc.media,
    )
    .into_iter()
    .filter(|i| !i.is_placeholder && !rc.notif_hidden.contains(&i.key))
    .collect();
    let title = rc.lang.t("widgets.kind_notifications");

    if rc.instance.size.is_compact() {
        let count = items.len().to_string();
        let number = rect(8.0, 16.0, w - 8.0, 58.0);
        draw_text_str(surface, &count, &fonts.hero_center, number, ink);
        let label = rect(6.0, 58.0, w - 6.0, 76.0);
        draw_text_str(surface, title, &fonts.micro_center, label, soft);
        return;
    }

    let rtl = rc.lang.is_rtl();
    let mirror = |r: D2D_RECT_F| {
        if rtl {
            rect(w - r.right, r.top, w - r.left, r.bottom)
        } else {
            r
        }
    };
    draw_text_str(
        surface,
        title,
        &fonts.title,
        mirror(rect(14.0, 13.0, w - 68.0, 35.0)),
        ink,
    );

    let rows = notification_rows(w, h);
    if items.is_empty() {
        let middle = rect(12.0, h * 0.5 - 10.0, w - 12.0, h * 0.5 + 10.0);
        let empty = rc.lang.t("widgets.notif_none");
        draw_text_str(surface, empty, &fonts.body_center, middle, soft);
    } else {
        let clear = notification_clear_rect(w);
        let hov = rc.hovered_action == Some(WidgetHitAction::NotificationsClear);
        if hov {
            round_fill(surface, clear, 12.0, color_with_alpha(t.surface_hover, a));
        }
        let _ = draw_vec_close_x(
            surface,
            (clear.left + clear.right) * 0.5,
            (clear.top + clear.bottom) * 0.5,
            11.0,
            if hov { ink } else { soft },
        );
    }

    let opened = rc.notif_open.map(usize::from).filter(|&i| i < items.len());
    for (slot, row) in rows.iter().enumerate() {
        // An opened card takes the whole list, so its text is read to the end.
        let (index, row) = match opened {
            Some(i) if slot == 0 => {
                let last = rows.last().map_or(row.bottom, |r| r.bottom);
                (i, rect(row.left, row.top, row.right, last))
            }
            Some(_) => break,
            None => (slot, *row),
        };
        let Some(item) = items.get(index) else {
            break;
        };
        let slot = slot as u8;
        let hovered = rc.hovered_action == Some(WidgetHitAction::NotificationToggle(slot))
            || rc.hovered_action == Some(WidgetHitAction::NotificationDismiss(slot));
        if hovered {
            let back = rect(
                row.left - 6.0,
                row.top + 2.0,
                row.right + 6.0,
                row.bottom - 2.0,
            );
            round_fill(surface, back, 10.0, color_with_alpha(t.text, 0.06 * a));
        } else if slot > 0 {
            let line = mirror(rect(row.left + 14.0, row.top, row.right, row.top + 1.0));
            round_fill(surface, line, 0.0, color_with_alpha(t.text, 0.08 * a));
        }
        let tone = match item.accent_tone {
            1 => t.accent,
            2 => t.warning,
            3 => t.success,
            _ => t.text_secondary,
        };
        let dot = mirror(rect(
            row.left,
            row.top + 12.0,
            row.left + 6.0,
            row.top + 18.0,
        ));
        dot_at(surface, dot, color_with_alpha(tone, a));
        let head = mirror(rect(
            row.left + 14.0,
            row.top + 6.0,
            row.right - 22.0,
            row.top + 24.0,
        ));
        draw_text_str(surface, &item.title, &fonts.body, head, ink);
        let body = mirror(rect(
            row.left + 14.0,
            row.top + 25.0,
            row.right,
            row.bottom - 5.0,
        ));
        if let Ok(brush) = surface.get_or_create_brush(soft) {
            surface.draw_text_wrapped_ellipsis(&item.subtitle, &fonts.sub, body, &brush.into());
        }
        if hovered {
            let r = mirror(notification_dismiss_rect(row));
            let on_it = rc.hovered_action == Some(WidgetHitAction::NotificationDismiss(slot));
            let _ = draw_vec_close_x(
                surface,
                (r.left + r.right) * 0.5,
                (r.top + r.bottom) * 0.5,
                9.0,
                if on_it { ink } else { soft },
            );
        }
    }

    if let Some((_, link)) = widget_action_rects_ex(rc.instance, w, h, rc.hovered)
        .into_iter()
        .find(|(act, _)| *act == WidgetHitAction::NotificationsOpenCenter)
    {
        let label = if w < 200.0 {
            rc.lang.t("common.open_verb")
        } else {
            rc.lang.t("widgets.notif_open_center")
        };
        let hov = rc.hovered_action == Some(WidgetHitAction::NotificationsOpenCenter);
        let color = if hov { ink } else { soft };
        draw_text_str(surface, label, &fonts.body_center, link, color);
    }
}

unsafe fn round_fill(surface: &GfxSurface, r: D2D_RECT_F, radius: f32, color: D2D1_COLOR_F) {
    if let Ok(b) = surface.get_or_create_brush(color) {
        surface.d2d_ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: r,
                radiusX: radius,
                radiusY: radius,
            },
            &b,
        );
    }
}

unsafe fn dot_at(surface: &GfxSurface, r: D2D_RECT_F, color: D2D1_COLOR_F) {
    if let Ok(b) = surface.get_or_create_brush(color) {
        surface.d2d_ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F {
                    x: (r.left + r.right) * 0.5,
                    y: (r.top + r.bottom) * 0.5,
                },
                radiusX: 3.0,
                radiusY: 3.0,
            },
            &b,
        );
    }
}

fn rect(left: f32, top: f32, right: f32, bottom: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left,
        top,
        right,
        bottom,
    }
}
