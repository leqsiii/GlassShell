//! App tabs, pages and dragging apps between them.

use super::*;

impl StartState {
    pub(super) fn tab_layout(&self) -> Option<TabLayout> {
        self.tab_layout_at(self.effective_widget_slot())
    }

    pub(super) fn tab_layout_at(&self, slot: usize) -> Option<TabLayout> {
        let page = self.prefs.active_page();
        if page.groups.is_empty() {
            return None;
        }
        let full_w = self.main_w() - PAD * 2.0;
        let strip_top = BODY_Y + slot.min(self.pinned_row_count()) as f32 * CELL_H + 12.0;
        let row_limit = (PAD + full_w - TAB_HANDLE_W - TAB_HANDLE_GAP).max(PAD + 24.0);
        let mut tabs = Vec::new();
        let mut x = PAD;
        let mut row_y = strip_top;
        for (i, group) in page.groups.iter().enumerate() {
            let w = self.tab_width(&self.group_name(i, &group.name));
            if x > PAD && x + w > row_limit {
                x = PAD;
                row_y += TAB_ROW;
            }
            tabs.push(TabGeom {
                rect: rect(x, row_y + 4.0, w, TAB_H),
                index: i,
            });
            x += w + TAB_GAP;
        }
        if x + 24.0 > row_limit && x > PAD {
            x = PAD;
            row_y += TAB_ROW;
        }
        let add = Some(rect(x, row_y + 5.0, 24.0, 24.0));
        let body_top = row_y + TAB_ROW;
        let active_idx = self
            .active_group_index()
            .unwrap_or(0)
            .min(page.groups.len() - 1);
        let active_group = &page.groups[active_idx];
        let cols = self.grid_cols();
        let rows = active_group.apps.len().div_ceil(cols).max(1);
        let tile_w = ((full_w - TAB_BODY_PAD * 2.0) / cols as f32).max(1.0);
        let body_h = TAB_BODY_PAD * 2.0 + rows as f32 * CELL_H;
        let body = rect(PAD, body_top, full_w, body_h);
        let mut tiles = Vec::new();
        for (ai, _) in active_group.apps.iter().enumerate() {
            let col = ai % cols;
            let row = ai / cols;
            tiles.push(TabTileGeom {
                rect: rect(
                    body.left + TAB_BODY_PAD + col as f32 * tile_w,
                    body.top + TAB_BODY_PAD + row as f32 * CELL_H,
                    tile_w,
                    CELL_H,
                ),
                group: active_idx,
                app: ai,
            });
        }
        Some(TabLayout {
            tabs,
            add,
            body,
            tiles,
            bottom: body.bottom,
        })
    }

    pub(super) fn home_tabs_bottom(&self) -> f32 {
        let rows = self.pinned_row_count();
        let mut bottom = if rows > 0 {
            self.pinned_row_top(rows - 1) + CELL_H
        } else {
            BODY_Y
        };
        if let Some(layout) = self.tab_layout() {
            bottom = bottom.max(layout.bottom);
        }
        bottom
    }

    pub(super) fn tab_at(&self, x: f32, y: f32) -> Option<usize> {
        let layout = self.tab_layout()?;
        let y = y + self.scroll;
        layout
            .tabs
            .iter()
            .find(|t| contains(&t.rect, x, y))
            .map(|t| t.index)
    }

    pub(super) fn tab_body_at(&self, x: f32, y: f32) -> bool {
        let Some(layout) = self.tab_layout() else {
            return false;
        };
        contains(&layout.body, x, y + self.scroll)
    }

    pub(super) fn tab_drag_order(&self, drag: &DragTab) -> Vec<usize> {
        let page = self.prefs.active_page();
        let len = page.groups.len();
        let Some(from) = page.groups.iter().position(|g| g.id == drag.group_id) else {
            return (0..len).collect();
        };
        let slot = drag.insert_slot.min(len);
        let target = if slot > from { slot - 1 } else { slot };
        reorder_preview_order(len, from, target)
    }

    pub(super) fn preview_tab_tabs(&self, order: &[usize]) -> (Vec<TabGeom>, Option<D2D_RECT_F>) {
        let page = self.prefs.active_page();
        let full_w = self.main_w() - PAD * 2.0;
        let strip_top = self.widget_strip_top();
        let row_limit = (PAD + full_w - TAB_HANDLE_W - TAB_HANDLE_GAP).max(PAD + 24.0);
        let mut tabs = Vec::new();
        let mut x = PAD;
        let mut row_y = strip_top;
        for &i in order {
            let Some(group) = page.groups.get(i) else {
                continue;
            };
            let w = self.tab_width(&self.group_name(i, &group.name));
            if x > PAD && x + w > row_limit {
                x = PAD;
                row_y += TAB_ROW;
            }
            tabs.push(TabGeom {
                rect: rect(x, row_y + 4.0, w, TAB_H),
                index: i,
            });
            x += w + TAB_GAP;
        }
        if x + 24.0 > row_limit && x > PAD {
            x = PAD;
            row_y += TAB_ROW;
        }
        (tabs, Some(rect(x, row_y + 5.0, 24.0, 24.0)))
    }

    pub(super) fn tab_insert_slot(&self, x: f32, y: f32) -> usize {
        let Some(layout) = self.tab_layout() else {
            return 0;
        };
        let y = y + self.scroll;
        let tabs = &layout.tabs;
        if tabs.is_empty() {
            return 0;
        }
        let mut chosen_start = 0;
        let mut chosen_end = 0;
        let mut best = f32::INFINITY;
        let mut i = 0;
        while i < tabs.len() {
            let row_cy = (tabs[i].rect.top + tabs[i].rect.bottom) * 0.5;
            let dist = (y - row_cy).abs();
            if dist < best {
                best = dist;
                chosen_start = i;
                let mut j = i;
                while j + 1 < tabs.len() && (tabs[j + 1].rect.top - tabs[i].rect.top).abs() < 1.0 {
                    j += 1;
                }
                chosen_end = j;
            }
            let row_top = tabs[i].rect.top;
            let mut j = i;
            while j + 1 < tabs.len() && (tabs[j + 1].rect.top - row_top).abs() < 1.0 {
                j += 1;
            }
            i = j + 1;
        }
        for (offset, tab) in tabs[chosen_start..=chosen_end].iter().enumerate() {
            if x < (tab.rect.left + tab.rect.right) * 0.5 {
                return chosen_start + offset;
            }
        }
        chosen_end + 1
    }

    pub(super) fn commit_rename(&mut self) {
        let Some(rn) = self.rename_group.take() else {
            return;
        };
        if self.prefs.set_group_name(&rn.group_id, &rn.buffer) {
            self.prefs_changed = true;
            self.rebuild();
        }
    }

    pub(super) fn page_title(&self) -> String {
        let page = self.prefs.active_page();
        if page.name.is_empty() {
            self.lang.t("start.pinned").to_string()
        } else {
            page.name.clone()
        }
    }

    pub(super) fn begin_rename_page(&mut self) {
        let page = self.prefs.active_page();
        let title = self.page_title();
        self.rename_group = None;
        self.rename_page = Some(RenameState::new(page.id.clone(), title));
        self.kick();
    }

    pub(super) fn commit_page_rename(&mut self) {
        let Some(rn) = self.rename_page.take() else {
            return;
        };
        let clean =
            glass_core::sanitize_start_menu_name(&rn.buffer, MAX_START_MENU_PAGE_NAME_CHARS);
        let stored = if clean == self.lang.t("start.pinned") {
            ""
        } else {
            rn.buffer.as_str()
        };
        let before = self
            .prefs
            .pages
            .iter()
            .find(|p| p.id == rn.group_id)
            .map(|p| p.name.clone());
        if self.prefs.set_page_name(&rn.group_id, stored) {
            let after = self
                .prefs
                .pages
                .iter()
                .find(|p| p.id == rn.group_id)
                .map(|p| p.name.clone());
            if before != after {
                self.prefs_changed = true;
            }
        }
    }

    pub(super) fn group_name(&self, index: usize, stored: &str) -> String {
        visible_group_label(stored, index + 1, self.lang.t("sm.group_label"))
    }

    pub(super) fn tab_width(&self, label: &str) -> f32 {
        let max_w = (self.main_w() - PAD * 2.0).max(TAB_MIN_W);
        let measured = self
            .surface
            .create_font_ex(
                glass_core::T_SECONDARY,
                FontWeight::Medium,
                TextAlign::Center,
                self.lang.is_rtl(),
            )
            .map(|font| self.surface.measure_text_width(label, &font))
            .unwrap_or_else(|_| label.chars().count() as f32 * 6.9);
        tab_pill_width(measured, max_w)
    }

    pub(super) fn tab_label(
        &self,
        label: &str,
        weight: FontWeight,
        rect: D2D_RECT_F,
        color: D2D1_COLOR_F,
    ) {
        if label.is_empty() {
            return;
        }
        let Ok(font) = self.surface.create_font_ex(
            glass_core::T_SECONDARY,
            weight,
            TextAlign::Center,
            self.lang.is_rtl(),
        ) else {
            return;
        };
        let Ok(brush) = self.surface.get_or_create_brush(color) else {
            return;
        };
        self.surface
            .draw_text_single_line_centered_ellipsis(label, &font, rect, &brush);
    }

    pub(super) fn begin_rename_group(&mut self, group_id: &str) {
        let page = self.prefs.active_page();
        let Some((index, group)) = page
            .groups
            .iter()
            .enumerate()
            .find(|(_, g)| g.id == group_id)
        else {
            return;
        };
        let name = self.group_name(index, &group.name);
        self.rename_page = None;
        self.last_title_click = None;
        self.rename_group = Some(RenameState::new(group_id.to_string(), name));
        self.kick();
    }

    pub(super) fn select_tab(&mut self, index: usize) {
        let Some(id) = self
            .prefs
            .active_page()
            .groups
            .get(index)
            .map(|g| g.id.clone())
        else {
            return;
        };
        if self.prefs.active_page().active_group != id {
            self.prefs.active_page_mut().active_group = id;
            self.prefs_changed = true;
            self.rebuild();
        }
    }

    pub(super) fn add_tab_group(&mut self) {
        if self.prefs.active_page().groups.len() >= MAX_START_MENU_GROUPS {
            self.show_toast(self.lang.t("sm.max_tabs"));
            return;
        }
        if let Some(id) = self.prefs.add_empty_group() {
            self.prefs_changed = true;
            self.rebuild();
            self.begin_rename_group(&id);
        }
    }

    pub(super) fn delete_tab_group(&mut self, index: usize) {
        let Some(id) = self
            .prefs
            .active_page()
            .groups
            .get(index)
            .map(|g| g.id.clone())
        else {
            return;
        };
        if self.prefs.remove_group(&id) {
            self.prefs_changed = true;
            self.rebuild();
        }
    }

    pub(super) fn add_page_action(&mut self) {
        if self.prefs.pages.len() >= MAX_START_MENU_PAGES {
            self.show_toast(self.lang.t("sm.max_pages"));
            return;
        }
        if self.prefs.add_page().is_some() {
            self.prefs_changed = true;
            self.scroll = 0.0;
            self.scroll_spring.snap(0.0);
            self.rebuild();
        }
    }

    pub(super) fn delete_page_action(&mut self) {
        if self.prefs.remove_active_page() {
            self.prefs_changed = true;
            self.scroll = 0.0;
            self.scroll_spring.snap(0.0);
            self.rebuild();
        }
    }

    pub(super) fn switch_page(&mut self, delta: i32) {
        let pages = self.prefs.pages.len();
        if pages <= 1 {
            return;
        }
        let current = self.prefs.active_page_index();
        let next = (current as i32 + delta).rem_euclid(pages as i32) as usize;
        self.set_page_index(next, delta.signum());
    }

    pub(super) fn set_page_index(&mut self, index: usize, direction: i32) {
        let Some(id) = self.prefs.pages.get(index).map(|p| p.id.clone()) else {
            return;
        };
        let previous = self.prefs.active_page_index();
        if self.prefs.set_active_page(&id) {
            self.page_prev = previous;
            self.prefs_changed = true;
            self.scroll = 0.0;
            self.scroll_spring.snap(0.0);
            self.rename_group = None;
            self.rename_page = None;
            self.last_title_click = None;
            self.rebuild();
            self.hover = None;
            self.glow = HoverFade::default();
            self.pressed = None;
            if direction != 0 && self.tokens.motion.enabled {
                self.page_from = page_slide_from(direction, self.lang.is_rtl());
                self.page_spring.snap(0.0);
                self.page_spring.set_target(1.0);
            } else {
                self.page_from = (0.0, 0.0);
                self.page_spring.snap(1.0);
            }
        }
    }

    pub(super) fn reorder_rect(&mut self, key: String, target: D2D_RECT_F) -> D2D_RECT_F {
        self.reorder_rect_delayed(key, target, 0.0)
    }

    pub(super) fn reorder_rect_tracking(
        &mut self,
        key: String,
        target: D2D_RECT_F,
        track: bool,
    ) -> D2D_RECT_F {
        let animated = self.reorder_rect(key.clone(), target);
        if !track {
            return animated;
        }
        if let Some(pos) = self.reorder_springs.get_mut(&key) {
            pos.x.snap(target.left);
            pos.y.snap(target.top);
            pos.target_x = target.left;
            pos.target_y = target.top;
            pos.delay = 0.0;
        }
        target
    }

    pub(super) fn reorder_rect_delayed(
        &mut self,
        key: String,
        target: D2D_RECT_F,
        delay: f32,
    ) -> D2D_RECT_F {
        let motion = self.tokens.motion;
        let config = motion.snappy_preset(true);
        let current = self
            .reorder_springs
            .entry(key)
            .or_insert_with(|| ReorderPos {
                x: Spring::new(target.left, config),
                y: Spring::new(target.top, config),
                target_x: target.left,
                target_y: target.top,
                delay: 0.0,
            });
        let changed = (current.target_x - target.left).abs() > 0.01
            || (current.target_y - target.top).abs() > 0.01;
        if changed {
            current.target_x = target.left;
            current.target_y = target.top;
            if motion.enabled && delay > 0.0 {
                current.delay = delay;
            } else if motion.enabled {
                current.delay = 0.0;
                current.x.set_target(target.left);
                current.y.set_target(target.top);
            } else {
                current.delay = 0.0;
                current.x.snap(target.left);
                current.y.snap(target.top);
            }
        }
        D2D_RECT_F {
            left: current.x.value,
            top: current.y.value,
            right: current.x.value + (target.right - target.left),
            bottom: current.y.value + (target.bottom - target.top),
        }
    }

    pub(super) fn reorder_slot_at(&self, source: AppSource, x: f32, y: f32) -> Option<DropSlot> {
        match source {
            AppSource::Pinned => {
                if self.view != View::Home {
                    return None;
                }
                (0..self.pinned_count()).find_map(|slot| {
                    self.entry_rect(slot)
                        .is_some_and(|r| contains(&self.mirror(r), x, y))
                        .then_some(DropSlot::Pinned(slot))
                })
            }
            AppSource::Tab(group, _) => {
                if let Some(idx) = self.pinned_drop_slot_at(x, y) {
                    return Some(DropSlot::Pinned(idx));
                }
                if self.active_group_index() != Some(group) {
                    return None;
                }
                let layout = self.tab_layout()?;
                layout.tiles.iter().find_map(|tile| {
                    let visual = shifted(self.mirror(tile.rect), -self.scroll);
                    contains(&visual, x, y).then_some(DropSlot::Group(tile.app))
                })
            }
        }
    }

    pub(super) fn drag_tab_target(&self) -> Option<usize> {
        match &self.drag {
            Some(DragState::App(d)) if d.active => self.tab_at(d.x, d.y),
            _ => None,
        }
    }

    pub(super) fn drag_body_target(&self) -> bool {
        match &self.drag {
            Some(DragState::App(d)) if d.active => self.tab_body_at(d.x, d.y),
            _ => false,
        }
    }

    /// The app to hand over to Windows now that the pointer is at `x`, `y`: one dragged out of the
    /// window, or one from a list that cannot be rearranged.
    pub(super) fn take_drag_out(&mut self, x: f32, y: f32) -> Option<String> {
        let path = match (&self.drag, &self.drag_out) {
            (Some(DragState::App(d)), _) if d.active && !self.contains(x, y) => {
                d.launch_path.clone()
            }
            (None, Some((path, x0, y0))) if (x - x0).hypot(y - y0) >= DRAG_THRESHOLD => {
                path.clone()
            }
            _ => return None,
        };
        self.drag = None;
        self.drag_out = None;
        self.pressed = None;
        self.press.set_target(1.0);
        Some(path)
    }

    fn contains(&self, x: f32, y: f32) -> bool {
        (0.0..self.width).contains(&x) && (0.0..self.height).contains(&y)
    }

    pub(super) fn drag_update(&mut self, x: f32, y: f32) -> bool {
        let Some(drag) = self.drag.as_mut() else {
            return false;
        };
        match drag {
            DragState::App(d) => {
                d.x = x;
                d.y = y;
                if !d.active {
                    let dist = ((x - d.start_x).powi(2) + (y - d.start_y).powi(2)).sqrt();
                    if dist >= DRAG_THRESHOLD {
                        d.active = true;
                    }
                }
            }
            DragState::TabBlock(b) => {
                b.y = y;
                if !b.active && (y - b.start_y).abs() >= DRAG_THRESHOLD {
                    b.active = true;
                }
            }
            DragState::Tab(t) => {
                t.x = x;
                t.y = y;
                if !t.active {
                    let dist = ((x - t.start_x).powi(2) + (y - t.start_y).powi(2)).sqrt();
                    if dist >= DRAG_THRESHOLD {
                        t.active = true;
                    }
                }
            }
        }
        let app_drag = match &self.drag {
            Some(DragState::App(d)) if d.active => {
                Some((d.source, d.source_page.clone(), d.page_hover))
            }
            _ => None,
        };
        if let Some((source, source_page, page_hover)) = app_drag {
            let active_id = self.prefs.active_page().id.clone();
            let pager_target = self.pager_page_target_at(x, y);
            let slot = if pager_target.is_some() {
                None
            } else if source_page == active_id {
                self.reorder_slot_at(source, x, y)
            } else {
                self.pinned_drop_slot_at(x, y).map(DropSlot::Pinned)
            };
            if let Some(DragState::App(d)) = self.drag.as_mut() {
                d.page_hover = match pager_target {
                    Some(target) => match page_hover {
                        Some((i, since)) if i == target => Some((i, since)),
                        _ => Some((target, Instant::now())),
                    },
                    None => None,
                };
                d.drop_slot = slot;
            }
        }
        let block_active = matches!(&self.drag, Some(DragState::TabBlock(b)) if b.active);
        if block_active {
            let slot = self.block_slot_at_y(y);
            if let Some(DragState::TabBlock(b)) = self.drag.as_mut() {
                b.slot = slot;
            }
        }
        let tab_active = matches!(&self.drag, Some(DragState::Tab(t)) if t.active);
        if tab_active {
            let slot = self.tab_insert_slot(x, y);
            if let Some(DragState::Tab(t)) = self.drag.as_mut() {
                t.insert_slot = slot;
            }
        }
        true
    }

    pub(super) fn activate_tab_app(&mut self, group: usize, app: usize) {
        self.run_tab_app_action(group, app, Action::Open);
    }

    pub(super) fn run_tab_app_action(&mut self, group: usize, app: usize, action: Action) {
        let Some(app) = self
            .prefs
            .active_page()
            .groups
            .get(group)
            .and_then(|g| g.apps.get(app))
            .cloned()
        else {
            return;
        };
        let entry = self.entry_for_path(&app.launch_path, &app.name);
        self.pending = Some(Pending::Run(entry, action));
        self.request_close();
    }

    pub(super) fn remove_tab_app(&mut self, group: usize, app: usize) {
        let Some((group_id, launch_path)) =
            self.prefs.active_page().groups.get(group).and_then(|g| {
                g.apps
                    .get(app)
                    .map(|a| (g.id.clone(), a.launch_path.clone()))
            })
        else {
            return;
        };
        if self.prefs.remove_group_app(&group_id, &launch_path) {
            self.prefs_changed = true;
            self.rebuild();
        }
    }

    pub(super) fn finish_drag_drop(&mut self, drag: DragState, x: f32, y: f32) {
        match drag {
            DragState::TabBlock(b) if b.active => {
                let slot = b.slot.min(self.pinned_row_count());
                if self.prefs.set_tabs_row(Some(slot)) {
                    self.prefs_changed = true;
                }
                self.rebuild();
            }
            DragState::App(d) if d.active => {
                let active_id = self.prefs.active_page().id.clone();
                if d.source_page != active_id {
                    let page = self.prefs.active_page().clone();
                    let to_group = self
                        .tab_at(x, y)
                        .and_then(|idx| page.groups.get(idx).map(|g| g.id.clone()))
                        .or_else(|| {
                            if self.tab_body_at(x, y) {
                                self.active_group_index()
                                    .and_then(|idx| page.groups.get(idx).map(|g| g.id.clone()))
                            } else {
                                None
                            }
                        });
                    let changed = match to_group {
                        Some(gid) => self.prefs.move_app_to_page_group(
                            &d.source_page,
                            d.source_group.as_deref(),
                            &d.launch_path,
                            &active_id,
                            &gid,
                        ),
                        None => {
                            let idx = self.pinned_drop_slot_at(x, y).unwrap_or(page.pinned.len());
                            self.prefs.move_app_to_page_pinned(
                                &d.source_page,
                                d.source_group.as_deref(),
                                &d.launch_path,
                                &active_id,
                                idx,
                            )
                        }
                    };
                    if changed {
                        self.prefs_changed = true;
                        self.settle_pins(&d.launch_path);
                        self.rebuild();
                    }
                    return;
                }
                let page = self.prefs.active_page().clone();
                if let Some(to) = d.drop_slot {
                    let changed = match (d.source, to) {
                        (AppSource::Pinned, DropSlot::Pinned(to)) => {
                            self.prefs.reorder_pinned(&d.launch_path, to)
                        }
                        (AppSource::Tab(group, _), DropSlot::Group(to)) => {
                            if self.active_group_index() != Some(group) {
                                false
                            } else {
                                page.groups.get(group).is_some_and(|g| {
                                    self.prefs.reorder_group_app(&g.id, &d.launch_path, to)
                                })
                            }
                        }
                        (AppSource::Tab(group, _), DropSlot::Pinned(to)) => {
                            page.groups.get(group).is_some_and(|g| {
                                self.prefs
                                    .move_group_app_to_pinned(&g.id, &d.launch_path, to)
                            })
                        }
                        (AppSource::Pinned, DropSlot::Group(_)) => false,
                    };
                    if changed {
                        self.prefs_changed = true;
                        self.settle_pins(&d.launch_path);
                        self.rebuild();
                    }
                    return;
                }
                if let Some(target_idx) = self.tab_at(x, y) {
                    let Some(target) = page.groups.get(target_idx) else {
                        return;
                    };
                    let changed = match d.source {
                        AppSource::Pinned => {
                            self.prefs.move_pinned_to_group(&d.launch_path, &target.id)
                        }
                        AppSource::Tab(from, _) => {
                            if from == target_idx {
                                false
                            } else {
                                let from_id = page
                                    .groups
                                    .get(from)
                                    .map(|g| g.id.clone())
                                    .unwrap_or_default();
                                self.prefs.move_group_app_to_group(
                                    &from_id,
                                    &d.launch_path,
                                    &target.id,
                                )
                            }
                        }
                    };
                    if changed {
                        self.prefs_changed = true;
                        self.rebuild();
                    } else if !matches!(d.source, AppSource::Tab(from, _) if from == target_idx) {
                        self.show_toast(self.lang.t("sm.group_full"));
                    }
                } else if self.tab_body_at(x, y) {
                    if let Some(active) = self.active_group_index() {
                        let Some(target) = page.groups.get(active) else {
                            return;
                        };
                        let changed = match d.source {
                            AppSource::Pinned => {
                                self.prefs.move_pinned_to_group(&d.launch_path, &target.id)
                            }
                            AppSource::Tab(from, _) if from != active => {
                                let from_id = page
                                    .groups
                                    .get(from)
                                    .map(|g| g.id.clone())
                                    .unwrap_or_default();
                                self.prefs.move_group_app_to_group(
                                    &from_id,
                                    &d.launch_path,
                                    &target.id,
                                )
                            }
                            AppSource::Tab(_, _) => false,
                        };
                        if changed {
                            self.prefs_changed = true;
                            self.rebuild();
                        } else if !matches!(d.source, AppSource::Tab(from, _) if from == active) {
                            self.show_toast(self.lang.t("sm.group_full"));
                        }
                    }
                }
            }
            DragState::Tab(t) if t.active => {
                let slot = self.tab_insert_slot(x, y);
                let from = self
                    .prefs
                    .active_page()
                    .groups
                    .iter()
                    .position(|g| g.id == t.group_id);
                if let Some(from) = from {
                    let target = if slot > from { slot - 1 } else { slot };
                    if self.prefs.reorder_group(&t.group_id, target) {
                        self.prefs_changed = true;
                        self.rebuild();
                    }
                }
            }
            _ => {}
        }
    }
}
