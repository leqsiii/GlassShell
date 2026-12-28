//! The Home and All apps views, search results and the side column.

use super::*;

impl StartState {
    pub(super) fn renaming_tab_index(&self) -> Option<usize> {
        let rn = self.rename_group.as_ref()?;
        self.prefs
            .active_page()
            .groups
            .iter()
            .position(|g| g.id == rn.group_id)
    }

    pub(super) fn tab_label_rect(&self, index: usize) -> Option<D2D_RECT_F> {
        let layout = self.tab_layout()?;
        let tab = layout.tabs.iter().find(|t| t.index == index)?;
        let r = self.mirror(shifted(tab.rect, -self.scroll));
        Some(rect(
            r.left + 4.0,
            r.top + 3.5,
            (r.right - r.left - 8.0).max(1.0),
            20.0,
        ))
    }

    pub(super) fn set_tab_cursor_from_x(&mut self, index: usize, x: f32) {
        let Some(label_rect) = self.tab_label_rect(index) else {
            return;
        };
        let weight = if self.active_group_index() == Some(index) {
            FontWeight::SemiBold
        } else {
            FontWeight::Medium
        };
        let Some(rn) = self.rename_group.as_ref() else {
            return;
        };
        let cursor = self.cursor_from_click(
            &rn.buffer,
            x,
            label_rect,
            glass_core::T_SECONDARY,
            weight,
            TextAlign::Center,
        );
        if let Some(rn) = self.rename_group.as_mut() {
            rn.cursor = cursor;
        }
    }

    pub(super) fn search_field(&mut self) {
        let field = self.search_field_rect();
        let state = ControlState {
            hovered: self.hover == Some(Target::Clear),
            ..ControlState::normal()
        };
        let clear = draw_search_field_editing(
            &self.surface,
            field,
            &self.query,
            self.query_cursor,
            self.lang.t("start.search_placeholder"),
            self.search_focused,
            true,
            state,
            &self.tokens,
            1.0,
            self.lang.is_rtl(),
        );
        self.hits.push((field, Target::SearchField));
        if let Some(r) = clear {
            self.hits.push((r, Target::Clear));
        }
    }

    /// A quiet line that explains an empty or reduced section.
    pub(super) fn note(&self, text: &str, r: D2D_RECT_F) {
        self.text(
            text,
            glass_core::T_CAPTION,
            FontWeight::Regular,
            TextAlign::Leading,
            self.mirror(rect(
                r.left + 8.0,
                r.top + 2.0,
                r.right - r.left - 16.0,
                r.bottom - r.top,
            )),
            self.tokens.text_secondary,
        );
    }

    pub(super) fn header(&self, title: &str, x: f32, y: f32, w: f32) {
        self.text(
            title,
            glass_core::T_SECONDARY,
            FontWeight::SemiBold,
            TextAlign::Leading,
            self.mirror(rect(x + 8.0, y + 4.0, w - 16.0, HEADER_H - 4.0)),
            self.tokens.text_secondary,
        );
    }

    /// The mouse's place in the results; the gliding highlight marks the selection.
    pub(super) fn highlight(&self, r: D2D_RECT_F, i: usize) {
        if self.view == View::Search && i != self.selected && self.hover == Some(Target::Entry(i)) {
            self.wash(r, 1.0);
        }
    }

    /// Icon, name and an optional second line, the shape shared by every list.
    pub(super) fn row(&mut self, i: usize, r: D2D_RECT_F, detail: Option<String>) {
        let Some((_, entry)) = self.entries.get(i).cloned() else {
            return;
        };
        let shown = self.mirror(r);
        self.highlight(shown, i);
        let h = r.bottom - r.top;
        let icon = self.mirror(rect(r.left + 8.0, r.top + (h - 24.0) * 0.5, 24.0, 24.0));
        self.icon(&entry, self.pressed_rect(Target::Entry(i), icon));
        let tx = r.left + 42.0;
        let tw = r.right - tx - 8.0;
        let name_top = if detail.is_some() {
            r.top + 5.0
        } else {
            r.top + (h - 18.0) * 0.5
        };
        self.text(
            &entry.name(self.lang),
            glass_core::T_BODY,
            FontWeight::Regular,
            TextAlign::Leading,
            self.mirror(rect(tx, name_top, tw, 18.0)),
            self.tokens.text,
        );
        if let Some(detail) = detail {
            self.text(
                &detail,
                glass_core::T_CAPTION,
                FontWeight::Regular,
                TextAlign::Leading,
                self.mirror(rect(tx, r.top + 23.0, tw, 16.0)),
                self.tokens.muted,
            );
        }
        self.hits.push((shown, Target::Entry(i)));
    }

    pub(super) fn stroke_round(&self, r: D2D_RECT_F, radius: f32, color: D2D1_COLOR_F, width: f32) {
        if let Ok(brush) = self.surface.get_or_create_brush(color) {
            let rounded = D2D1_ROUNDED_RECT {
                rect: r,
                radiusX: radius,
                radiusY: radius,
            };
            unsafe {
                self.surface
                    .d2d_ctx
                    .DrawRoundedRectangle(&rounded, &brush, width, None);
            }
        }
    }

    pub(super) fn draw_tab_layout(&mut self, layout: &TabLayout) {
        let scroll = self.scroll;
        let active = self.active_group_index();
        let page = self.prefs.active_page().clone();
        let self_rename = self.rename_group.clone();
        let drag_tab_target = self.drag_tab_target();
        let drag_body_target = self.drag_body_target();
        let active_page_id = self.prefs.active_page().id.clone();
        let app_drag = match &self.drag {
            Some(DragState::App(d)) if d.active && d.source_page == active_page_id => {
                Some((d.source, d.drop_slot, d.launch_path.clone()))
            }
            _ => None,
        };
        let tab_dragging = matches!(&self.drag, Some(DragState::Tab(t)) if t.active);
        let tab_order = match &self.drag {
            Some(DragState::Tab(t)) if t.active => self.tab_drag_order(t),
            _ => (0..page.groups.len()).collect(),
        };
        let (visual_tabs, visual_add) = if tab_dragging {
            self.preview_tab_tabs(&tab_order)
        } else {
            (layout.tabs.clone(), layout.add)
        };
        let block_dragging = matches!(&self.drag, Some(DragState::TabBlock(b)) if b.active);
        let block_dy = self.block_drag_offset();
        let body_color = neutral_gray(0.50);
        let mut active_tab: Option<(D2D_RECT_F, usize)> = None;
        for tab in &visual_tabs {
            let Some(group) = page.groups.get(tab.index) else {
                continue;
            };
            let content = self.mirror(shifted(tab.rect, block_dy));
            let key = format!("tab:{}", group.id);
            let animated = self.reorder_rect_tracking(key, content, block_dragging);
            let r = shifted(animated, -scroll);
            if active == Some(tab.index) {
                active_tab = Some((r, tab.index));
                continue;
            }
            let hovered = self.hover == Some(Target::Tab(tab.index));
            let drop_target = drag_tab_target == Some(tab.index);
            let pill = rect(
                r.left,
                r.top,
                r.right - r.left,
                (r.bottom - r.top - 3.0).max(1.0),
            );
            self.fill(pill, 8.0, neutral_gray(if hovered { 0.44 } else { 0.32 }));
            self.stroke_round(
                pill,
                8.0,
                if drop_target {
                    color_with_alpha(self.tokens.accent, 0.95)
                } else {
                    self.tokens.border
                },
                if drop_target { 1.5 } else { 1.0 },
            );
            let label_rect = rect(
                r.left + 8.0,
                r.top + 3.5,
                (r.right - r.left - 16.0).max(1.0),
                20.0,
            );
            let label = match &self_rename {
                Some(rn) if rn.group_id == group.id => rn.buffer.clone(),
                _ => self.group_name(tab.index, &group.name),
            };
            self.tab_label(
                &label,
                FontWeight::Medium,
                label_rect,
                if hovered {
                    self.tokens.text
                } else {
                    self.tokens.text_secondary
                },
            );
            if let Some(rn) = &self_rename {
                if rn.group_id == group.id {
                    let cx = self.caret_x(
                        &rn.buffer,
                        rn.cursor,
                        label_rect,
                        glass_core::T_SECONDARY,
                        FontWeight::Medium,
                        TextAlign::Center,
                    );
                    self.draw_text_caret(cx, (label_rect.top + label_rect.bottom) * 0.5);
                }
            }
            self.hits.push((r, Target::Tab(tab.index)));
        }
        if let Some(add) = visual_add {
            let add_target = self.mirror(shifted(add, block_dy));
            let add_anim =
                self.reorder_rect_tracking("tabadd".to_string(), add_target, block_dragging);
            let r = shifted(add_anim, -scroll);
            let hovered = self.hover == Some(Target::TabAdd);
            self.fill(r, 7.0, neutral_gray(if hovered { 0.44 } else { 0.32 }));
            self.stroke_round(r, 7.0, self.tokens.border, 1.0);
            self.text(
                "+",
                glass_core::T_BODY,
                FontWeight::SemiBold,
                TextAlign::Center,
                rect(r.left, r.top + 2.0, r.right - r.left, 18.0),
                if hovered {
                    self.tokens.text
                } else {
                    self.tokens.text_secondary
                },
            );
            self.hits.push((r, Target::TabAdd));
        }
        let handle_target = self.mirror(shifted(self.tab_handle_rect(), block_dy));
        let handle_anim =
            self.reorder_rect_tracking("tabhandle".to_string(), handle_target, block_dragging);
        let r = shifted(handle_anim, -scroll);
        if self.show_tab_block_handle() {
            let hot = self.hover == Some(Target::TabBlockGrip)
                || matches!(self.drag, Some(DragState::TabBlock(_)));
            self.fill(r, 7.0, neutral_gray(if hot { 0.44 } else { 0.32 }));
            if hot {
                self.stroke_round(r, 7.0, color_with_alpha(self.tokens.accent, 0.55), 1.0);
            }
            let color = color_with_alpha(self.tokens.text_secondary, if hot { 0.95 } else { 0.70 });
            let gx = r.left + (r.right - r.left - 6.0) * 0.5;
            let gy = r.top + (r.bottom - r.top - 10.0) * 0.5;
            for row in 0..3 {
                for col in 0..2 {
                    self.fill(
                        rect(gx + col as f32 * 4.0, gy + row as f32 * 4.0, 2.0, 2.0),
                        1.0,
                        color,
                    );
                }
            }
            self.hits.push((r, Target::TabBlockGrip));
        }
        let body_target = self.mirror(shifted(layout.body, block_dy));
        let body_animated =
            self.reorder_rect_tracking("tabbody".to_string(), body_target, block_dragging);
        let body = shifted(body_animated, -scroll);
        let active_drop = active_tab
            .as_ref()
            .is_some_and(|(_, index)| drag_body_target || drag_tab_target == Some(*index));
        let body_border = if active_drop {
            color_with_alpha(self.tokens.accent, 0.95)
        } else {
            self.tokens.border
        };
        let body_border_w = if active_drop { 1.5 } else { 1.0 };
        let gap = active_tab.map(|(r, _)| (r.left, r.right));
        let top_left = if gap.is_some_and(|(a, _)| a <= body.left + 0.5) {
            0.0
        } else {
            TAB_BODY_R
        };
        let body_radii = [top_left, TAB_BODY_R, TAB_BODY_R, TAB_BODY_R];
        if let Some(geometry) = self.rounded_tab_path(body, body_radii, None) {
            if let Ok(brush) = self.surface.get_or_create_brush(body_color) {
                unsafe {
                    self.surface
                        .d2d_ctx
                        .FillGeometry(&geometry, &brush, None::<&ID2D1Brush>);
                }
            }
        }
        if let Some(geometry) = self.rounded_tab_path(body, body_radii, gap) {
            if let Ok(brush) = self.surface.get_or_create_brush(body_border) {
                unsafe {
                    self.surface
                        .d2d_ctx
                        .DrawGeometry(&geometry, &brush, body_border_w, None);
                }
            }
        }
        if let Some((r, index)) = active_tab {
            let active_rect = rect(r.left, r.top, r.right - r.left, (body.top - r.top).max(1.0));
            self.fill_top_rounded(active_rect, 8.0, body_color);
            if active_drop {
                if let Some(geometry) = self.tab_cap_path(active_rect, 8.0) {
                    if let Ok(brush) = self.surface.get_or_create_brush(body_border) {
                        unsafe {
                            self.surface.d2d_ctx.DrawGeometry(
                                &geometry,
                                &brush,
                                body_border_w,
                                None,
                            );
                        }
                    }
                }
            }
            if let Some(group) = page.groups.get(index) {
                let label_rect = rect(
                    r.left + 8.0,
                    r.top + 3.5,
                    (r.right - r.left - 16.0).max(1.0),
                    20.0,
                );
                let label = match &self_rename {
                    Some(rn) if rn.group_id == group.id => rn.buffer.clone(),
                    _ => self.group_name(index, &group.name),
                };
                self.tab_label(&label, FontWeight::SemiBold, label_rect, self.tokens.text);
                if let Some(rn) = &self_rename {
                    if rn.group_id == group.id {
                        let cx = self.caret_x(
                            &rn.buffer,
                            rn.cursor,
                            label_rect,
                            glass_core::T_SECONDARY,
                            FontWeight::SemiBold,
                            TextAlign::Center,
                        );
                        self.draw_text_caret(cx, (label_rect.top + label_rect.bottom) * 0.5);
                    }
                }
            }
            self.hits.push((r, Target::Tab(index)));
        }
        let tile_group = layout.tiles.first().map(|t| t.group);
        let tile_order = tile_group
            .and_then(|g| page.groups.get(g))
            .map(|group| {
                let len = group.apps.len();
                match app_drag.as_ref() {
                    Some((AppSource::Tab(src_group, from), Some(DropSlot::Group(to)), _))
                        if Some(*src_group) == tile_group && active == tile_group =>
                    {
                        reorder_preview_order(len, *from, *to)
                    }
                    _ => (0..len).collect(),
                }
            })
            .unwrap_or_default();
        for (slot, tile) in layout.tiles.iter().enumerate() {
            let Some(group) = page.groups.get(tile.group) else {
                continue;
            };
            let Some(&app_index) = tile_order.get(slot) else {
                continue;
            };
            let Some(app) = group.apps.get(app_index) else {
                continue;
            };
            let entry = self.entry_for_path(&app.launch_path, &app.name);
            let content = self.mirror(shifted(tile.rect, block_dy));
            let key = format!("t:{}:{}", group.id, app.launch_path);
            let cols = self.grid_cols();
            let animated = if block_dragging {
                self.reorder_rect_tracking(key, content, true)
            } else {
                let delay = if matches!(app_drag, Some((AppSource::Tab(..), _, _))) {
                    row_stagger_delay(slot / cols)
                } else {
                    0.0
                };
                self.reorder_rect_delayed(key, content, delay)
            };
            let cell = shifted(animated, -scroll);
            let cx = (cell.left + cell.right) * 0.5;
            let target = Target::TabApp(tile.group, app_index);
            let dragging_this = app_drag.as_ref().is_some_and(|(source, _, path)| {
                matches!(source, AppSource::Tab(g, _) if *g == tile.group)
                    && path.eq_ignore_ascii_case(&app.launch_path)
            });
            if dragging_this {
                continue;
            }
            let icon_r = rect(cx - 18.0, cell.top + 12.0, 36.0, 36.0);
            self.icon(&entry, self.pressed_rect(target, icon_r));
            self.grid_label(&entry.name(self.lang), cell);
            self.hits.push((cell, target));
        }
    }

    pub(super) fn draw_pager(&mut self) {
        if !self.pager_visible() {
            return;
        }
        let pages = self.prefs.pages.len();
        let current = self.prefs.active_page_index();
        let drag_hover_page = match &self.drag {
            Some(DragState::App(d)) if d.active => d.page_hover.map(|(i, _)| i),
            _ => None,
        };
        let cx = self.main_w() * 0.5;
        let cy = self.footer_top() - 14.0;
        let step = glass_core::design::PAGE_MARK_STEP;
        let half = (pages.saturating_sub(1) as f32) * step * 0.5;
        let arrived = self.page_spring.value;
        let prev = rect(cx - half - 30.0, cy - 11.0, 22.0, 22.0);
        let next = rect(cx + half + 8.0, cy - 11.0, 22.0, 22.0);
        for (target, r, hovered) in [
            (Target::PagePrev, prev, self.hover == Some(Target::PagePrev)),
            (Target::PageNext, next, self.hover == Some(Target::PageNext)),
        ] {
            if hovered {
                self.fill(r, 6.0, color_with_alpha(self.tokens.text, 0.07));
            }
            let color = color_with_alpha(self.tokens.text, if hovered { 1.0 } else { 0.55 });
            let center_x = (r.left + r.right) * 0.5;
            let center_y = (r.top + r.bottom) * 0.5;
            let drawn = if target == Target::PagePrev {
                draw_vec_chevron_left(&self.surface, center_x, center_y, 14.0, color)
            } else {
                draw_vec_chevron_right(&self.surface, center_x, center_y, 14.0, color)
            };
            if let Err(e) = drawn {
                log_msg(
                    LogLevel::Warn,
                    "start",
                    &format!("Cannot draw pager arrow: {e}"),
                );
            }
            self.hits.push((r, target));
        }
        for i in 0..pages {
            let dx = cx + (i as f32 - (pages - 1) as f32 * 0.5) * step;
            let hovered = self.hover == Some(Target::PageDot(i)) || drag_hover_page == Some(i);
            let shown = if i == current {
                arrived
            } else if i == self.page_prev {
                (1.0 - arrived).max(0.0)
            } else {
                0.0
            };
            let mark = glass_gfx::StateMark::page(shown, hovered);
            if let Err(e) =
                glass_gfx::draw_state_mark(&self.surface, dx, cy, mark, &self.tokens, 1.0)
            {
                log_msg(
                    LogLevel::Warn,
                    "start",
                    &format!("Cannot draw page dot: {e}"),
                );
            }
            self.hits
                .push((rect(dx - 9.0, cy - 9.0, 18.0, 18.0), Target::PageDot(i)));
        }
    }

    pub(super) fn draw_view_toggle_button(&mut self) {
        self.button(
            rect(self.main_w() - PAD - 132.0, HEADER_Y - 2.0, 132.0, 28.0),
            self.lang.t("start.all_apps"),
            Target::ViewToggle,
        );
    }

    pub(super) fn draw_home(&mut self) {
        let full_w = self.main_w() - PAD * 2.0;
        let header_w = full_w - 140.0;
        if self.rename_page.is_some() {
            self.fill(
                rect(PAD, HEADER_Y, header_w, HEADER_H),
                6.0,
                color_with_alpha(self.tokens.text, 0.07),
            );
            self.stroke_round(
                rect(PAD, HEADER_Y, header_w, HEADER_H),
                6.0,
                color_with_alpha(self.tokens.text, 0.22),
                1.0,
            );
            let text_rect = self.page_title_text_rect(header_w);
            if let Some(rn) = &self.rename_page {
                if !rn.buffer.is_empty() {
                    self.text(
                        &rn.buffer,
                        glass_core::T_SECONDARY,
                        FontWeight::SemiBold,
                        TextAlign::Leading,
                        text_rect,
                        self.tokens.text_secondary,
                    );
                }
                let cx = self.caret_x(
                    &rn.buffer,
                    rn.cursor,
                    text_rect,
                    glass_core::T_SECONDARY,
                    FontWeight::SemiBold,
                    TextAlign::Leading,
                );
                self.draw_text_caret(cx, HEADER_Y + HEADER_H * 0.5);
            }
        } else {
            let title = self.page_title();
            self.text(
                &title,
                glass_core::T_SECONDARY,
                FontWeight::SemiBold,
                TextAlign::Leading,
                self.page_title_text_rect(header_w),
                self.tokens.text_secondary,
            );
        }
        self.hits.push((
            self.mirror(rect(PAD, HEADER_Y, header_w, HEADER_H)),
            Target::PageTitle,
        ));
        if self.apps.is_empty() && self.entries.is_empty() {
            self.note(
                self.lang.t("common.loading"),
                rect(PAD, BODY_Y + 8.0, full_w, HEADER_H),
            );
        }
        let viewport_bottom = self.content_bottom();
        let clip = self.mirror(rect(0.0, BODY_Y, self.main_w(), viewport_bottom - BODY_Y));
        unsafe {
            self.surface
                .d2d_ctx
                .PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        let first_hit = self.hits.len();
        if let Some(layout) = self.tab_layout() {
            self.draw_tab_layout(&layout);
        }
        if self.show_recent && self.recent_loaded && self.recent.is_empty() {
            let top = self.recent_header_top() - self.scroll;
            self.header(self.section_title(Section::Recent), PAD, top, full_w);
            self.note(
                self.lang.t("logo.no_recent"),
                rect(PAD, top + HEADER_H + 4.0, full_w, HEADER_H),
            );
        }
        let pinned_total = self
            .entries
            .iter()
            .take_while(|(s, _)| *s == Section::Pinned)
            .count();
        let active_page_id = self.prefs.active_page().id.clone();
        let app_drag = match &self.drag {
            Some(DragState::App(d)) if d.active && d.source_page == active_page_id => {
                Some((d.source, d.drop_slot, d.launch_path.clone()))
            }
            _ => None,
        };
        let cross_page_pinned_slot = match &self.drag {
            Some(DragState::App(d)) if d.active && d.source_page != active_page_id => {
                match d.drop_slot {
                    Some(DropSlot::Pinned(idx)) => Some(idx),
                    _ => None,
                }
            }
            _ => None,
        };
        let pinned_order = match app_drag.as_ref() {
            Some((AppSource::Pinned, Some(DropSlot::Pinned(to)), path)) => {
                let from = self.entries[..pinned_total].iter().position(
                    |(_, e)| matches!(e, Entry::App(a) if a.launch_path.eq_ignore_ascii_case(path)),
                );
                from.map(|from| reorder_preview_order(pinned_total, from, *to))
                    .unwrap_or_else(|| (0..pinned_total).collect())
            }
            _ => (0..pinned_total).collect(),
        };
        let mut recent_header = false;
        for i in 0..self.entries.len() {
            let slot = if self.entries[i].0 == Section::Pinned {
                pinned_order.iter().position(|&orig| orig == i).unwrap_or(i)
            } else {
                i
            };
            let Some(r) = self.entry_rect(slot) else {
                continue;
            };
            if r.bottom <= BODY_Y || r.top >= viewport_bottom {
                continue;
            }
            match self.entries[i].0 {
                Section::Pinned => {
                    let Some((_, entry)) = self.entries.get(i).cloned() else {
                        continue;
                    };
                    let Some(path) = (match &entry {
                        Entry::App(a) => Some(a.launch_path.as_str()),
                        _ => None,
                    }) else {
                        continue;
                    };
                    let content = self.mirror(shifted(r, self.scroll));
                    let key = format!("p:{path}");
                    let row = slot / self.grid_cols();
                    let delay = if matches!(app_drag.as_ref(), Some((AppSource::Pinned, _, _))) {
                        row_stagger_delay(row)
                    } else {
                        0.0
                    };
                    let animated = self.reorder_rect_delayed(key, content, delay);
                    let shown = shifted(animated, -self.scroll);
                    let dragging_this = app_drag.as_ref().is_some_and(|(source, _, drag_path)| {
                        matches!(source, AppSource::Pinned) && drag_path.eq_ignore_ascii_case(path)
                    });
                    if dragging_this {
                        continue;
                    }
                    let (rise, alpha) = self.reveal(slot / self.grid_cols());
                    let _fade = self.surface.push_opacity_layer(alpha, shifted(shown, rise));
                    let cell = shifted(shown, rise);
                    let cx = (cell.left + cell.right) * 0.5;
                    self.icon(
                        &entry,
                        self.pressed_rect(
                            Target::Entry(i),
                            rect(cx - 18.0, cell.top + 12.0, 36.0, 36.0),
                        ),
                    );
                    self.grid_label(&entry.name(self.lang), cell);
                    self.hits.push((shown, Target::Entry(i)));
                }
                _ => {
                    if !recent_header {
                        recent_header = true;
                        self.header(
                            self.section_title(Section::Recent),
                            PAD,
                            self.recent_header_top() - self.scroll,
                            full_w,
                        );
                    }
                    let (rise, alpha) = self.reveal(PIN_ROWS);
                    let _fade = self
                        .surface
                        .push_opacity_layer(alpha, shifted(self.mirror(r), rise));
                    self.row(i, shifted(r, rise), None);
                }
            }
        }
        unsafe {
            self.surface.d2d_ctx.PopAxisAlignedClip();
        }
        let bottom = viewport_bottom;
        for (r, _) in &mut self.hits[first_hit..] {
            r.top = r.top.max(BODY_Y);
            r.bottom = r.bottom.min(bottom);
        }
        let pinned_slot_highlight = match app_drag.as_ref() {
            Some((AppSource::Tab(..), Some(DropSlot::Pinned(idx)), _)) => Some(*idx),
            _ => cross_page_pinned_slot,
        };
        if let Some(idx) = pinned_slot_highlight {
            let cell = self.pinned_cell_rect(idx, full_w);
            if cell.bottom > BODY_Y && cell.top < bottom {
                let r = self.mirror(rect(
                    cell.left + 4.0,
                    cell.top + 4.0,
                    (cell.right - cell.left - 8.0).max(1.0),
                    (cell.bottom - cell.top - 8.0).max(1.0),
                ));
                self.fill(r, 10.0, color_with_alpha(self.tokens.accent, 0.14));
                self.stroke_round(r, 10.0, color_with_alpha(self.tokens.accent, 0.85), 1.5);
            }
        }
    }

    pub(super) fn draw_all_apps(&mut self) {
        let full_w = self.main_w() - PAD * 2.0;
        self.header(
            self.section_title(Section::AllApps),
            PAD,
            HEADER_Y,
            full_w - 140.0,
        );
        self.button(
            rect(self.main_w() - PAD - 132.0, HEADER_Y - 2.0, 132.0, 28.0),
            self.lang.t("start.back"),
            Target::ViewToggle,
        );
        let clip = self.mirror(rect(0.0, BODY_Y, self.main_w(), self.footer_top() - BODY_Y));
        unsafe {
            self.surface
                .d2d_ctx
                .PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        let first_hit = self.hits.len();
        for i in 0..self.entries.len() {
            match self.entry_rect(i) {
                Some(r) if r.bottom > BODY_Y && r.top < self.footer_top() => self.row(i, r, None),
                _ => {}
            }
        }
        unsafe {
            self.surface.d2d_ctx.PopAxisAlignedClip();
        }
        self.draw_scrollbar();
        // A half-hidden row is only clickable where it shows.
        let bottom = self.footer_top();
        for (r, _) in &mut self.hits[first_hit..] {
            r.top = r.top.max(BODY_Y);
            r.bottom = r.bottom.min(bottom);
        }
    }

    pub(super) fn draw_search(&mut self) {
        let mut last = None;
        for i in 0..self.entries.len() {
            let Some(r) = self.entry_rect(i) else {
                continue;
            };
            let section = self.entries[i].0;
            if last != Some(section) {
                last = Some(section);
                self.header(
                    self.section_title(section),
                    PAD,
                    r.top - HEADER_H,
                    self.list_w(),
                );
            }
            let detail = match &self.entries[i].1 {
                Entry::File(f) => Some(parent_folder(&f.path)),
                _ => None,
            };
            self.row(i, r, detail);
        }

        if self.index_off {
            // Under the last row, where the user looks for the missing files.
            if let Some(r) = self
                .entries
                .len()
                .checked_sub(1)
                .and_then(|i| self.entry_rect(i))
            {
                self.note(
                    self.lang.t("start.index_off"),
                    rect(PAD, r.bottom + 4.0, self.list_w(), HEADER_H),
                );
            }
        }

        let pane_x = PAD + self.list_w() + 12.0;
        let pane_w = (self.main_w() - PAD - pane_x).max(60.0);
        let pane = rect(pane_x, HEADER_Y, pane_w, self.footer_top() - HEADER_Y - 8.0);
        self.chip(self.mirror(pane), R_ITEM);
        let Some((section, entry)) = self.entries.get(self.selected).cloned() else {
            return;
        };
        let cx = pane_x + pane_w * 0.5;
        self.icon(
            &entry,
            self.mirror(rect(cx - 32.0, HEADER_Y + 28.0, 64.0, 64.0)),
        );
        let line = |y: f32| rect(pane_x + 12.0, y, pane_w - 24.0, 20.0);
        self.text(
            &entry.name(self.lang),
            glass_core::T_TITLE,
            FontWeight::SemiBold,
            TextAlign::Center,
            self.mirror(line(HEADER_Y + 108.0)),
            self.tokens.text,
        );
        let kind = match &entry {
            Entry::File(f) => parent_folder(&f.path),
            _ => self.section_title(section).to_string(),
        };
        self.text(
            &kind,
            glass_core::T_CAPTION,
            FontWeight::Regular,
            TextAlign::Center,
            self.mirror(line(HEADER_Y + 130.0)),
            self.tokens.muted,
        );
        self.rule(
            HEADER_Y + 164.0,
            self.mirror(pane).left + 12.0,
            self.mirror(pane).right - 12.0,
        );
        for (n, (action, label)) in self.actions_for(&entry).into_iter().enumerate() {
            self.button(
                rect(
                    pane_x + 12.0,
                    HEADER_Y + 176.0 + n as f32 * 38.0,
                    pane_w - 24.0,
                    32.0,
                ),
                label,
                Target::Button(action),
            );
        }
    }

    pub(super) fn draw_side(&mut self) {
        let edge = self.mirror(rect(self.main_w(), 0.0, SIDE_W, self.height));
        let line_x = if self.lang.is_rtl() {
            edge.right
        } else {
            edge.left
        };
        self.fill(
            rect(line_x - 0.5, PAD, 1.0, self.height - PAD * 2.0),
            0.0,
            if self.tokens.dark {
                HAIRLINE_DARK
            } else {
                HAIRLINE_LIGHT
            },
        );

        let user = std::env::var("USERNAME").unwrap_or_default();
        self.draw_avatar(
            self.mirror(rect(
                self.main_w() + (SIDE_W - AVATAR) * 0.5,
                PAD,
                AVATAR,
                AVATAR,
            )),
            &user,
        );
        self.text(
            &user,
            glass_core::T_TITLE,
            FontWeight::SemiBold,
            TextAlign::Center,
            self.mirror(rect(
                self.main_w() + 8.0,
                PAD + AVATAR + 12.0,
                SIDE_W - 16.0,
                22.0,
            )),
            self.tokens.text,
        );
        self.hits.push((
            self.mirror(rect(
                self.main_w() + 8.0,
                PAD - 4.0,
                SIDE_W - 16.0,
                AVATAR + 12.0 + 22.0 + 8.0,
            )),
            Target::Account,
        ));

        let links = self.links();
        for (i, link) in links.iter().enumerate() {
            let hit = self.link_rect(i);
            if hit.bottom > self.height - PAD - POWER_BAND {
                break;
            }
            let (rise, alpha) = self.reveal(i);
            let r = shifted(hit, rise);
            let _fade = self.surface.push_opacity_layer(alpha, r);
            let name = match link {
                Link::Shell(t) => t.name.clone(),
                Link::WindowsSettings => self.lang.t("settings.title").to_string(),
                Link::GlassShell => "GlassShell".to_string(),
            };
            let icon_x = self.main_w() + 16.0;
            let icon_r = self.pressed_rect(
                Target::Link(i),
                self.mirror(rect(icon_x, r.top + 8.0, 18.0, 18.0)),
            );
            let bitmap = match link {
                Link::Shell(t) => self.icons.get(&t.id).and_then(Option::as_ref),
                _ => None,
            };
            match bitmap {
                Some(bmp) => self.bitmap(bmp, icon_r),
                None => {
                    if let Err(e) = draw_vec_gear(
                        &self.surface,
                        (icon_r.left + icon_r.right) * 0.5,
                        (icon_r.top + icon_r.bottom) * 0.5,
                        14.0,
                        self.tokens.muted,
                    ) {
                        log_msg(
                            LogLevel::Warn,
                            "start",
                            &format!("Cannot draw a glyph: {e}"),
                        );
                    }
                }
            }
            self.text(
                &name,
                glass_core::T_BODY,
                FontWeight::Regular,
                TextAlign::Leading,
                self.mirror(rect(icon_x + 28.0, r.top + 8.0, SIDE_W - 52.0, 18.0)),
                self.tokens.text,
            );
            self.hits.push((hit, Target::Link(i)));
        }

        let cx = self.main_w() + SIDE_W * 0.5;
        let cy = self.height - PAD - POWER_R;
        let hit = self.mirror(rect(
            cx - POWER_R,
            cy - POWER_R,
            POWER_R * 2.0,
            POWER_R * 2.0,
        ));
        let hot = self.hover == Some(Target::Power);
        let pressed = self.pressed == Some(Target::Power);
        let plate = self.pressed_rect(Target::Power, hit);
        let fill_alpha = if pressed && hot {
            0.10
        } else if hot {
            0.07
        } else {
            0.0
        };
        if fill_alpha > 0.0 {
            self.fill(
                plate,
                POWER_R,
                color_with_alpha(self.tokens.text, fill_alpha),
            );
        }
        let _ = draw_vec_power(
            &self.surface,
            (hit.left + hit.right) * 0.5,
            (hit.top + hit.bottom) * 0.5,
            POWER_GLYPH,
            self.tokens.text,
        );
        self.hits.push((hit, Target::Power));
    }

    /// The account picture in a circle, or the user's initial when there is none.
    pub(super) fn draw_avatar(&self, r: D2D_RECT_F, user: &str) {
        let radius = (r.right - r.left) * 0.5;
        self.chip(r, radius);
        let Some(ref bmp) = self.picture else {
            let initial: String = user.chars().take(1).flat_map(char::to_uppercase).collect();
            self.text(
                &initial,
                glass_core::T_DISPLAY,
                FontWeight::SemiBold,
                TextAlign::Center,
                rect(r.left, r.top + radius - 14.0, r.right - r.left, 28.0),
                self.tokens.text,
            );
            return;
        };
        let circle = D2D1_ROUNDED_RECT {
            rect: r,
            radiusX: radius,
            radiusY: radius,
        };
        let Ok(geometry) = self.surface.get_or_create_rounded_rect_geometry(circle) else {
            return;
        };
        let mut layer = D2D1_LAYER_PARAMETERS1 {
            contentBounds: r,
            geometricMask: ManuallyDrop::new(Some(geometry.into())),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity: 1.0,
            opacityBrush: ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS1_NONE,
        };
        unsafe {
            self.surface.d2d_ctx.PushLayer(&layer, None);
            self.bitmap(bmp, r);
            self.surface.d2d_ctx.PopLayer();
            // PushLayer took its own reference.
            ManuallyDrop::drop(&mut layer.geometricMask);
        }
    }

    pub(super) fn draw_toast(&self) {
        let Some((text, started)) = &self.toast else {
            return;
        };
        let elapsed = started.elapsed().as_millis();
        if elapsed >= TOAST_MS {
            return;
        }
        let fade = ((TOAST_MS - elapsed) as f32 / 220.0).clamp(0.0, 1.0);
        let w =
            (text.chars().count() as f32 * 6.6 + 36.0).clamp(80.0, (self.width - 32.0).max(80.0));
        let h = 36.0;
        let r = rect((self.width - w) * 0.5, self.height - 24.0 - h, w, h);
        self.fill(
            self.mirror(r),
            h * 0.5,
            color_with_alpha(self.tokens.pill_glass_bg, 0.92 * fade),
        );
        self.stroke_round(
            self.mirror(r),
            h * 0.5,
            color_with_alpha(self.tokens.border, fade),
            1.0,
        );
        self.text(
            text,
            glass_core::T_BODY,
            FontWeight::Regular,
            TextAlign::Center,
            self.mirror(rect(
                r.left + 12.0,
                r.top + 7.0,
                r.right - r.left - 24.0,
                20.0,
            )),
            color_with_alpha(self.tokens.text, fade),
        );
    }

    pub(super) fn draw_drag_overlay(&self) {
        let Some(drag) = &self.drag else {
            return;
        };
        match drag {
            DragState::App(d) if d.active => {
                let entry = self.entry_for_path(&d.launch_path, &d.name);
                let gx = (d.x - 38.0).clamp(4.0, (self.width - 80.0).max(4.0));
                let gy = (d.y - 58.0).clamp(4.0, (self.height - 92.0).max(4.0));
                let r = self.mirror(rect(gx, gy, 76.0, 88.0));
                self.fill(r, 12.0, color_with_alpha(self.tokens.pill_glass_bg, 0.95));
                self.stroke_round(r, 12.0, self.tokens.border, 1.0);
                let cx = (r.left + r.right) * 0.5;
                self.icon(&entry, rect(cx - 19.0, r.top + 10.0, 38.0, 38.0));
                self.text(
                    &entry.name(self.lang),
                    glass_core::T_CAPTION,
                    FontWeight::Regular,
                    TextAlign::Center,
                    rect(r.left + 4.0, r.top + 54.0, r.right - r.left - 8.0, 24.0),
                    self.tokens.text,
                );
            }
            DragState::Tab(t) if t.active => {
                let w = self.tab_width(&t.name);
                let gx = (t.x - w * 0.5).clamp(4.0, (self.width - w - 4.0).max(4.0));
                let gy = (t.y - 32.0).clamp(4.0, (self.height - 32.0).max(4.0));
                let r = self.mirror(rect(gx, gy, w, 26.0));
                self.fill(r, 8.0, color_with_alpha(self.tokens.pill_glass_bg, 0.96));
                self.stroke_round(r, 8.0, self.tokens.border, 1.0);
                self.tab_label(
                    &t.name,
                    FontWeight::Medium,
                    rect(r.left + 8.0, r.top + 4.0, (w - 16.0).max(1.0), 18.0),
                    self.tokens.text,
                );
            }
            _ => {}
        }
    }
}
