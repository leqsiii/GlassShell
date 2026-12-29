//! Search text, scrolling, selection and resizing.

use super::*;

impl StartState {
    pub(super) fn rebuild_search(&mut self) {
        let q = self.query.trim().to_string();
        let ql = q.to_lowercase();
        if let Some(value) = eval_math_expression(&q) {
            self.entries.push((
                Section::Calc,
                Entry::Calc(format!("= {}", format_calc_number(value))),
            ));
        }
        let mut apps: Vec<(i32, &InstalledApp)> = self
            .apps
            .iter()
            .filter_map(|a| fuzzy_app_score(&a.name, &ql).map(|s| (s, a)))
            .collect();
        apps.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
        self.entries.extend(
            apps.into_iter()
                .take(5)
                .map(|(_, a)| (Section::Apps, Entry::App(a.clone()))),
        );
        let words: Vec<&str> = ql.split_whitespace().collect();
        self.entries.extend(
            self.tasks
                .iter()
                .filter(|t| {
                    let name = t.name.to_lowercase();
                    words.iter().all(|w| name.contains(w))
                })
                .take(4)
                .map(|t| (Section::Settings, Entry::Task(t.clone()))),
        );
        self.entries.extend(
            self.files
                .iter()
                .take(5)
                .map(|f| (Section::Files, Entry::File(f.clone()))),
        );
        // The web entry always stays on screen: make room for it.
        while self
            .entries
            .len()
            .checked_sub(1)
            .and_then(|i| self.entry_rect(i))
            .is_some_and(|r| r.bottom + HEADER_H * 2.0 + ROW_H > self.footer_top())
        {
            self.entries.pop();
        }
        self.entries.push((Section::Web, Entry::Web(q)));
    }

    pub(super) fn query_changed(&mut self) {
        clamp_cursor(&self.query, &mut self.query_cursor);
        let q = self.query.trim().to_string();
        self.set_view(if q.is_empty() {
            View::Home
        } else {
            View::Search
        });
        self.selected = 0;
        self.side_focus = None;
        // Old hits would describe the previous query until the worker answers.
        self.files.retain(|f| {
            let name = f.name.to_lowercase();
            q.to_lowercase()
                .split_whitespace()
                .all(|w| name.contains(w))
        });
        if !q.is_empty() && self.search_tx.send(q).is_err() {
            log_msg(LogLevel::Warn, "start", "The search thread has stopped");
        }
        self.rebuild();
    }

    pub(super) fn mirror(&self, r: D2D_RECT_F) -> D2D_RECT_F {
        if self.lang.is_rtl() {
            D2D_RECT_F {
                left: self.width - r.right,
                right: self.width - r.left,
                ..r
            }
        } else {
            r
        }
    }

    pub(super) fn actions_for(&self, entry: &Entry) -> Vec<(Action, &'static str)> {
        let lang = self.lang;
        let mut out = vec![(Action::Open, lang.t("common.open_verb"))];
        match entry {
            Entry::App(a) => {
                if self.is_program(&a.launch_path) {
                    out.push((Action::Admin, lang.t("lp.run_admin")));
                }
                out.push((Action::Location, lang.t("lp.open_location")));
                out.push((
                    Action::Pin,
                    lang.t(if self.is_pinned(&a.launch_path) {
                        "start.unpin"
                    } else {
                        "start.pin"
                    }),
                ));
            }
            Entry::File(_) => out.push((Action::Location, lang.t("lp.open_location"))),
            Entry::Recent(r) if !r.target.is_empty() => out.push((
                Action::Pin,
                lang.t(if self.is_pinned(&r.target) {
                    "start.unpin"
                } else {
                    "start.pin"
                }),
            )),
            Entry::Recent(_) | Entry::Task(_) | Entry::Calc(_) | Entry::Web(_) => {}
        }
        out
    }

    /// False for a pinned document or folder.
    fn is_program(&self, path: &str) -> bool {
        let ext = std::path::Path::new(path).extension();
        ext.is_some_and(|e| {
            ["exe", "lnk", "bat", "cmd", "msc"]
                .iter()
                .any(|p| e.eq_ignore_ascii_case(p))
        }) || self
            .apps
            .iter()
            .any(|a| a.launch_path.eq_ignore_ascii_case(path))
    }

    pub(super) fn activate(&mut self, index: usize, action: Action) {
        let Some((_, entry)) = self.entries.get(index).cloned() else {
            return;
        };
        if action == Action::Pin {
            let app = match entry {
                Entry::App(a) => Some((a.name, a.launch_path)),
                Entry::Recent(r) => Some((r.name, r.target)),
                _ => None,
            };
            if let Some((name, launch_path)) = app {
                let app = StartMenuGroupApp { name, launch_path };
                match self.prefs.toggle_pin(&app) {
                    Ok(true) => {
                        self.prefs_changed = true;
                        self.settle_pins(&app.launch_path);
                        self.show_toast(self.lang.t("sm.pinned_toast"));
                    }
                    Ok(false) => {
                        self.prefs_changed = true;
                        self.show_toast(self.lang.t("sm.unpinned_toast"));
                    }
                    Err(_) => self.show_toast(self.lang.t("sm.group_full")),
                }
                self.rebuild();
            }
            return;
        }
        self.pending = Some(Pending::Run(entry, action));
        self.request_close();
    }

    pub(super) fn request_icons(&mut self) {
        let mut wanted: Vec<(String, Option<String>)> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(i, _)| {
                self.entry_rect(*i)
                    .is_some_and(|r| r.bottom >= BODY_Y - ROW_H && r.top <= self.content_bottom())
            })
            .filter_map(|(_, (_, e))| e.icon_source())
            .collect();
        if let Some(layout) = self.tab_layout() {
            if let Some(active) = self.active_group_index() {
                if let Some(group) = self.prefs.active_page().groups.get(active) {
                    for tile in &layout.tiles {
                        if let Some(app) = group.apps.get(tile.app) {
                            let r = shifted(tile.rect, -self.scroll);
                            if r.bottom >= BODY_Y && r.top <= self.content_bottom() {
                                wanted.push((app.launch_path.clone(), None));
                            }
                        }
                    }
                }
            }
        }
        wanted.extend(self.links.iter().map(|l| (l.id.clone(), None)));
        let wanted: Vec<(String, Option<String>)> = wanted
            .into_iter()
            .filter(|(key, _)| !self.icons.contains_key(key) && !self.in_flight.contains(key))
            .collect();
        if wanted.is_empty() {
            return;
        }
        let worker = self.icon_worker.get_or_insert_with(|| {
            SpotIconWorker::start(self.hwnd.0 as isize, Arc::clone(&self.alive))
        });
        for (key, icon_path) in wanted {
            let job = SpotIconJob {
                key: key.clone(),
                kind: SpotIconJobKind::App {
                    launch_path: key.clone(),
                    icon_path,
                },
            };
            if worker.tx.send(job).is_ok() {
                self.in_flight.insert(key);
            }
        }
    }

    pub(super) fn drain_icons(&mut self) {
        let Some(ref worker) = self.icon_worker else {
            return;
        };
        let batch: Vec<(String, SpotRawIcon)> = worker
            .ready
            .lock()
            .map(|mut q| std::mem::take(&mut *q))
            .unwrap_or_default();
        for (key, raw) in batch {
            self.in_flight.remove(&key);
            let bitmap = raw.and_then(|(w, h, px)| self.surface.create_icon_bitmap(w, h, &px).ok());
            self.icons.insert(key, bitmap);
        }
    }

    pub(super) fn drain_inbox(&mut self) {
        let Ok((index_off, recent, tasks, files, links, picture)) =
            self.inbox.lock().map(|mut i| {
                (
                    i.index_off,
                    i.recent.take(),
                    i.tasks.take(),
                    i.files.take(),
                    i.links.take(),
                    i.picture.take(),
                )
            })
        else {
            return;
        };
        self.index_off = index_off;
        if let Some(r) = recent {
            self.recent_loaded = true;
            self.recent = r;
        }
        if let Some(t) = tasks {
            self.tasks = t;
        }
        if let Some(links) = links {
            self.links = links;
        }
        if let Some((w, h, px)) = picture {
            self.picture = self
                .surface
                .create_icon_bitmap(w, h, &px)
                .map_err(|e| log_msg(LogLevel::Warn, "start", &format!("No avatar: {e}")))
                .ok();
        }
        if let Some((query, hits)) = files {
            if query == self.query.trim() {
                self.files = hits;
            }
        }
        self.rebuild();
    }

    pub(super) fn scrollbar_contains(&self, x: f32, y: f32) -> bool {
        if self.view != View::AllApps || self.all_apps_scroll_max() <= 0.0 {
            return false;
        }
        let visible_h = self.footer_top() - BODY_Y;
        let content_h = self.entries.len() as f32 * ROW_H;
        let max = self.all_apps_scroll_max();
        if scrollbar_thumb(BODY_Y, visible_h, content_h, self.scroll, max).is_none() {
            return false;
        }
        let x_center = self.main_w() - 7.0;
        let x_center = if self.lang.is_rtl() {
            self.width - x_center
        } else {
            x_center
        };
        x >= x_center - SCROLLBAR_W * 0.5 - SCROLLBAR_HIT_PAD
            && x <= x_center + SCROLLBAR_W * 0.5 + SCROLLBAR_HIT_PAD
            && y >= BODY_Y
            && y <= self.footer_top()
    }

    pub(super) fn begin_scrollbar_drag(&mut self, y: f32) -> bool {
        if self.view != View::AllApps || self.all_apps_scroll_max() <= 0.0 {
            return false;
        }
        let visible_h = self.footer_top() - BODY_Y;
        let content_h = self.entries.len() as f32 * ROW_H;
        let max = self.all_apps_scroll_max();
        let Some((top, thumb_h)) = scrollbar_thumb(BODY_Y, visible_h, content_h, self.scroll, max)
        else {
            return false;
        };
        let offset = if y >= top && y <= top + thumb_h {
            y - top
        } else {
            thumb_h * 0.5
        };
        self.scrollbar_drag = Some(offset);
        self.scrollbar_drag_to(y);
        true
    }

    pub(super) fn scrollbar_drag_to(&mut self, y: f32) {
        let Some(offset) = self.scrollbar_drag else {
            return;
        };
        let visible_h = self.footer_top() - BODY_Y;
        let content_h = self.entries.len() as f32 * ROW_H;
        let max = self.all_apps_scroll_max();
        let Some((_, thumb_h)) = scrollbar_thumb(BODY_Y, visible_h, content_h, self.scroll, max)
        else {
            return;
        };
        let max_top = (visible_h - thumb_h).max(1.0);
        let top = (y - offset - BODY_Y).clamp(0.0, max_top);
        let target = (top / max_top * max).clamp(0.0, max);
        self.scroll_spring.set_target(target);
        self.scroll_spring.snap(target);
        self.scroll = self.scroll_spring.value;
        self.layers = None;
        self.scrollbar_last_activity = Some(Instant::now());
        self.request_icons();
    }

    pub(super) fn draw_scrollbar(&mut self) {
        let alpha = self.scrollbar_alpha.value.clamp(0.0, 1.0);
        if alpha <= 0.01 {
            return;
        }
        let Some((r, _, _)) = self.all_apps_scrollbar() else {
            return;
        };
        let active = self.scrollbar_drag.is_some() || self.hover == Some(Target::Scrollbar);
        let mut color = if active {
            self.tokens.muted
        } else {
            self.tokens.border
        };
        color.a *= alpha;
        self.fill(r, SCROLLBAR_W * 0.5, color);
    }

    pub(super) fn scroll_by(&mut self, delta: f32) {
        let content = match self.view {
            View::Home => {
                let viewport = (self.content_bottom() - BODY_Y).max(1.0);
                (self.home_content_height() - viewport).max(0.0)
            }
            View::AllApps => {
                (self.entries.len() as f32 * ROW_H - (self.footer_top() - BODY_Y)).max(0.0)
            }
            View::Search => return,
        };
        let Some(target) = plan_scroll(content, self.scroll_spring.target, delta) else {
            if self.scroll_spring.target != 0.0 || self.scroll != 0.0 {
                self.scroll_spring.snap(0.0);
                self.scroll = 0.0;
                self.request_icons();
            }
            return;
        };
        if self.view == View::AllApps && target != self.scroll_spring.target {
            self.scrollbar_last_activity = Some(Instant::now());
        }
        self.scroll_spring.set_target(target);
        if !self.tokens.motion.enabled {
            self.scroll_spring.snap(self.scroll_spring.target);
            self.scroll = self.scroll_spring.value;
            self.request_icons();
        }
    }

    pub(super) fn move_selection(&mut self, vk: u16) {
        let len = self.entries.len();
        if len == 0 {
            return;
        }
        // The first arrow press only shows where the selection is.
        if !std::mem::replace(&mut self.focus_visible, true) && self.view != View::Search {
            return;
        }
        let horizontal = vk == VK_LEFT.0 || vk == VK_RIGHT.0;
        let forward = if self.lang.is_rtl() && horizontal {
            vk == VK_LEFT.0
        } else {
            vk == VK_RIGHT.0 || vk == VK_DOWN.0
        };
        let step = match (self.view, horizontal) {
            (View::Home, false) => match self.entries[self.selected].0 {
                Section::Pinned => self.grid_cols(),
                _ => 2,
            },
            (_, true) if self.view != View::Home => return,
            _ => 1,
        };
        self.selected = if forward {
            (self.selected + step).min(len - 1)
        } else {
            self.selected.saturating_sub(step)
        };
        if self.view == View::AllApps {
            if let Some(r) = self.entry_rect(self.selected) {
                // Measured against where the list is heading, not where it is mid-scroll.
                let shift = self.scroll - self.scroll_spring.target;
                if r.top + shift < BODY_Y {
                    self.scroll_by(r.top + shift - BODY_Y);
                } else if r.bottom + shift > self.footer_top() {
                    self.scroll_by(r.bottom + shift - self.footer_top());
                }
            }
        }
    }

    pub(super) fn begin_resize(&mut self, hwnd: HWND, edge: ResizeEdge) -> bool {
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt) }.is_err() {
            return false;
        }
        let panel_h_px = ((self.height * self.dpi / 96.0).round() as i32).max(1);
        self.resize_drag = Some(ResizeDrag {
            edge,
            start_cursor_px: (pt.x, pt.y),
            start_rect_px: (self.x_px, self.y_px, self.w_px, panel_h_px),
            dpi: self.dpi,
            inset_px: self.inset_px,
            work_px: self.work_px,
        });
        self.drag = None;
        self.pressed = None;
        self.hover = None;
        self.rename_group = None;
        unsafe {
            let _ = SetCapture(hwnd);
        }
        self.kick();
        true
    }

    pub(super) fn handle_resize_move(&mut self, hwnd: HWND) {
        let Some(drag) = self.resize_drag else {
            return;
        };
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt) }.is_err() {
            return;
        }
        let dx = pt.x - drag.start_cursor_px.0;
        let dy = pt.y - drag.start_cursor_px.1;
        let (sx, sy, sw, sh) = drag.start_rect_px;
        let mut left = sx;
        let mut top = sy;
        let mut right = sx + sw;
        let mut bottom = sy + sh;
        if drag.edge.has_left() {
            left = sx + dx;
        }
        if drag.edge.has_right() {
            right = sx + sw + dx;
        }
        if drag.edge.has_top() {
            top = sy + dy;
        }
        if drag.edge.has_bottom() {
            bottom = sy + sh + dy;
        }
        let scale = drag.dpi / 96.0;
        let (wl, wt, wr, wb) = drag.work_px;
        let margin_px = (12.0 * scale).round() as i32;
        let bottom_limit = wb - drag.inset_px - margin_px;
        let cap_w = ((START_MENU_MAX_WIDTH * scale).round() as i32).max(1);
        let cap_h = ((START_MENU_MAX_HEIGHT * scale).round() as i32).max(1);
        let min_w = ((START_MENU_MIN_WIDTH * scale).round() as i32).min(cap_w);
        let min_h = ((START_MENU_MIN_HEIGHT * scale).round() as i32).min(cap_h);
        if drag.edge.has_left() {
            left = left.clamp(right - cap_w, right - min_w).max(wl);
        } else if drag.edge.has_right() {
            right = right.clamp(left + min_w, left + cap_w).min(wr);
        }
        if drag.edge.has_top() {
            top = top.clamp(bottom - cap_h, bottom - min_h).max(wt);
        } else if drag.edge.has_bottom() {
            bottom = bottom
                .clamp(top + min_h, top + cap_h)
                .min(bottom_limit)
                .max(top + min_h);
        }
        let new_w = (right - left).max(1);
        let panel_h = (bottom - top).max(1);
        let panel_h_px = ((self.height * scale).round() as i32).max(1);
        if new_w == self.w_px && panel_h == panel_h_px && left == self.x_px && top == self.y_px {
            return;
        }
        let slide_px = (CARD_ENTER_SLIDE_DIP * scale).round() as i32;
        self.x_px = left;
        self.y_px = top;
        self.w_px = new_w;
        self.width = new_w as f32 * 96.0 / drag.dpi;
        self.height = panel_h as f32 * 96.0 / drag.dpi;
        self.h_px = panel_h + slide_px;
        self.size_changed = true;
        self.layers = None;
        self.applied_pose = None;
        if let Err(e) = self
            .surface
            .resize(new_w.max(1) as u32, self.h_px.max(1) as u32, self.dpi)
        {
            log_msg(LogLevel::Warn, "start", &format!("Cannot resize: {e}"));
        }
        if let Err(e) = unsafe {
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                left,
                top,
                new_w,
                self.h_px,
                SWP_NOACTIVATE | SWP_NOZORDER,
            )
        } {
            log_msg(LogLevel::Warn, "start", &format!("Cannot place: {e}"));
        }
        let max_scroll = (self.home_content_height() - (self.content_bottom() - BODY_Y)).max(0.0);
        if self.scroll_spring.target > max_scroll {
            self.scroll_spring.set_target(max_scroll);
        }
        self.apply_pose_deferred();
    }

    pub(super) fn finish_resize(&mut self) {
        if self.resize_drag.is_some() {
            self.handle_resize_move(self.hwnd);
            self.resize_drag = None;
            self.pressed = None;
            self.hover = None;
            unsafe {
                let _ = ReleaseCapture();
            }
        }
    }

    pub(super) fn target_at(&self, x_px: i32, y_px: i32) -> Option<Target> {
        let (x, y) = (x_px as f32 * 96.0 / self.dpi, y_px as f32 * 96.0 / self.dpi);
        if self.scrollbar_contains(x, y) {
            return Some(Target::Scrollbar);
        }
        self.hits
            .iter()
            .rev()
            .find(|(r, _)| contains(r, x, y))
            .map(|(_, t)| *t)
    }
}
