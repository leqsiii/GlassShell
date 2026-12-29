//! Small drawing helpers.

use super::*;

impl StartState {
    /// Aims the highlight at what is focused; it keeps its velocity when retargeted mid-flight.
    /// Its vertical position is kept in list coordinates so scrolling carries it along.
    pub(super) fn sync_pill(&mut self) {
        let by_key = std::mem::take(&mut self.pill_at_once);
        let pointed = self.pointed();
        self.glow.follow(pointed, &self.tokens.motion);
        let target = match self.side_focus {
            _ if pointed.is_some() => None,
            Some(i) => Some((self.link_rect(i), 0.0)),
            None if self.focus_visible || self.view == View::Search => self
                .entry_rect(self.selected)
                .map(|r| (self.mirror(r), self.scroll)),
            None => None,
        };
        match target {
            Some((r, scroll)) => {
                let to = [r.left, r.top + scroll, r.right - r.left, r.bottom - r.top];
                let jump = by_key || self.pill_alpha.value < 0.05 || !self.tokens.motion.enabled;
                for (spring, value) in self.pill.iter_mut().zip(to) {
                    if jump {
                        spring.snap(value);
                    } else {
                        spring.set_target(value);
                    }
                }
                self.pill_alpha.set_target(1.0);
                if by_key {
                    self.pill_alpha.snap(1.0);
                }
            }
            None => self.pill_alpha.set_target(0.0),
        }
        if !self.tokens.motion.enabled {
            self.pill_alpha.snap(self.pill_alpha.target);
            self.view_spring.snap(1.0);
            self.page_spring.snap(1.0);
            self.press.snap(1.0);
        }
    }

    /// The item the mouse highlights. In the results the highlight stays on the selection.
    pub(super) fn pointed(&self) -> Option<Target> {
        if !self.by_pointer {
            return None;
        }
        match self.side_focus {
            Some(i) => Some(Target::Link(i)),
            None => pointer_target(self.hover, self.focus_visible, self.selected, self.view),
        }
    }

    pub(super) fn draw_glow(&self) {
        let links = (0..self.links().len()).map(|i| (Target::Link(i), Some(self.link_rect(i))));
        for (target, r) in links {
            self.draw_glow_at(target, r);
        }
        if self.view == View::Search {
            return;
        }
        let in_list = self.view == View::AllApps;
        if in_list {
            let clip = rect(0.0, BODY_Y, self.width, self.footer_top() - BODY_Y);
            unsafe {
                self.surface
                    .d2d_ctx
                    .PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            }
        }
        for i in 0..self.entries.len() {
            let r = self.entry_rect(i).map(|r| self.mirror(r));
            self.draw_glow_at(Target::Entry(i), r);
        }
        if self.view == View::Home {
            if let Some(layout) = self.tab_layout() {
                for tile in &layout.tiles {
                    let r = Some(self.mirror(shifted(tile.rect, -self.scroll)));
                    self.draw_glow_at(Target::TabApp(tile.group, tile.app), r);
                }
            }
        }
        if in_list {
            unsafe {
                self.surface.d2d_ctx.PopAxisAlignedClip();
            }
        }
    }

    pub(super) fn draw_glow_at(&self, target: Target, r: Option<D2D_RECT_F>) {
        let level = self.glow.level(target);
        if let Some(r) = r.filter(|_| level > 0.0) {
            self.wash(self.pressed_rect(target, r), level);
        }
    }

    pub(super) fn draw_pill(&self) {
        self.draw_glow();
        let alpha = self.pill_alpha.value.clamp(0.0, 1.0);
        if alpha <= 0.01 {
            return;
        }
        let [x, y, w, h] = [0, 1, 2, 3].map(|i| self.pill[i].value);
        let in_list = matches!(self.view, View::Home | View::AllApps) && self.side_focus.is_none();
        let top = if in_list { y - self.scroll } else { y };
        let r = self.pressed_rect(
            self.side_focus
                .map_or(Target::Entry(self.selected), Target::Link),
            rect(x, top, w, h),
        );
        if in_list {
            let bottom = if self.view == View::Home {
                self.content_bottom()
            } else {
                self.footer_top()
            };
            let clip = self.mirror(rect(0.0, BODY_Y, self.main_w(), (bottom - BODY_Y).max(0.0)));
            unsafe {
                self.surface
                    .d2d_ctx
                    .PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            }
            self.wash(r, alpha);
            unsafe {
                self.surface.d2d_ctx.PopAxisAlignedClip();
            }
        } else {
            self.wash(r, alpha);
        }
    }

    /// Hover and selection.
    pub(super) fn wash(&self, r: D2D_RECT_F, fade: f32) {
        draw_tile_plate(&self.surface, r, R_ITEM, &self.tokens, 1.0, fade);
    }

    /// A resting chip, pane or icon well.
    pub(super) fn chip(&self, r: D2D_RECT_F, radius: f32) {
        draw_tile_plate(&self.surface, r, radius, &self.tokens, 0.0, 1.0);
    }

    /// `r` shrunk about its centre while `target` is held down or springing back.
    pub(super) fn pressed_rect(&self, target: Target, r: D2D_RECT_F) -> D2D_RECT_F {
        if self.pressed != Some(target) {
            return r;
        }
        let k = (1.0 - self.press.value) * 0.5;
        let (dx, dy) = ((r.right - r.left) * k, (r.bottom - r.top) * k);
        D2D_RECT_F {
            left: r.left + dx,
            top: r.top + dy,
            right: r.right - dx,
            bottom: r.bottom - dy,
        }
    }

    pub(super) fn text(
        &self,
        text: &str,
        size: f32,
        weight: FontWeight,
        align: TextAlign,
        r: D2D_RECT_F,
        color: D2D1_COLOR_F,
    ) {
        self.surface
            .draw_tabular_line(text, size, weight, align, self.lang.is_rtl(), r, color);
    }

    pub(super) fn fill(&self, r: D2D_RECT_F, radius: f32, color: D2D1_COLOR_F) {
        if let Ok(brush) = self.surface.get_or_create_brush(color) {
            let rounded = D2D1_ROUNDED_RECT {
                rect: r,
                radiusX: radius,
                radiusY: radius,
            };
            unsafe {
                self.surface.d2d_ctx.FillRoundedRectangle(&rounded, &brush);
            }
        }
    }

    /// Rounded top corners, square bottom, single fill pass for the active tab.
    pub(super) fn fill_top_rounded(&self, r: D2D_RECT_F, radius: f32, color: D2D1_COLOR_F) {
        let w = r.right - r.left;
        let h = r.bottom - r.top;
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let rad = radius.min(w * 0.5).min(h * 0.5);
        if h <= rad {
            self.fill(r, rad, color);
            return;
        }
        let clip = rect(r.left, r.top, w, h - rad);
        unsafe {
            self.surface
                .d2d_ctx
                .PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        self.fill(r, rad, color);
        unsafe {
            self.surface.d2d_ctx.PopAxisAlignedClip();
        }
        self.fill(rect(r.left, r.bottom - rad, w, rad), 0.0, color);
    }

    /// Rounded tab cap open along the bottom so it joins the tab body border.
    pub(super) fn tab_cap_path(&self, r: D2D_RECT_F, radius: f32) -> Option<ID2D1PathGeometry> {
        let w = r.right - r.left;
        let h = r.bottom - r.top;
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        let rad = radius.min(w * 0.5).min(h * 0.5);
        let point = |x: f32, y: f32| D2D_POINT_2F { x, y };
        let arc = |p: D2D_POINT_2F, rad: f32| D2D1_ARC_SEGMENT {
            point: p,
            size: D2D_SIZE_F {
                width: rad,
                height: rad,
            },
            rotationAngle: 0.0,
            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
            arcSize: D2D1_ARC_SIZE_SMALL,
        };
        unsafe {
            let factory = self.surface.d2d_ctx.GetFactory().ok()?;
            let geometry = factory.CreatePathGeometry().ok()?;
            let sink = geometry.Open().ok()?;
            sink.SetFillMode(D2D1_FILL_MODE_WINDING);
            sink.BeginFigure(point(r.left, r.bottom), D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddLine(point(r.left, r.top + rad));
            if rad > 0.0 {
                let seg = arc(point(r.left + rad, r.top), rad);
                sink.AddArc(&seg);
            }
            sink.AddLine(point(r.right - rad, r.top));
            if rad > 0.0 {
                let seg = arc(point(r.right, r.top + rad), rad);
                sink.AddArc(&seg);
            }
            sink.AddLine(point(r.right, r.bottom));
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            sink.Close().ok()?;
            drop(sink);
            Some(geometry)
        }
    }

    /// Rounded-rect path with per-corner radii (TL, TR, BR, BL). `cut_top` leaves the top
    /// border open between its two x coordinates so the connected tab hides the seam.
    pub(super) fn rounded_tab_path(
        &self,
        r: D2D_RECT_F,
        radii: [f32; 4],
        cut_top: Option<(f32, f32)>,
    ) -> Option<ID2D1PathGeometry> {
        let w = r.right - r.left;
        let h = r.bottom - r.top;
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        let max_r = (w * 0.5).min(h * 0.5);
        let [tl, tr, br, bl] = radii.map(|v| v.clamp(0.0, max_r));
        let point = |x: f32, y: f32| D2D_POINT_2F { x, y };
        let arc = |p: D2D_POINT_2F, rad: f32| D2D1_ARC_SEGMENT {
            point: p,
            size: D2D_SIZE_F {
                width: rad,
                height: rad,
            },
            rotationAngle: 0.0,
            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
            arcSize: D2D1_ARC_SIZE_SMALL,
        };
        unsafe {
            let factory = self.surface.d2d_ctx.GetFactory().ok()?;
            let geometry = factory.CreatePathGeometry().ok()?;
            let sink = geometry.Open().ok()?;
            sink.SetFillMode(D2D1_FILL_MODE_WINDING);
            let (start, begin) = match cut_top {
                None => (point(r.left + tl, r.top), D2D1_FIGURE_BEGIN_FILLED),
                Some((a, b)) => {
                    let a = a.clamp(r.left + tl, r.right - tr);
                    let b = b.clamp(a, r.right - tr);
                    (point(b, r.top), D2D1_FIGURE_BEGIN_HOLLOW)
                }
            };
            sink.BeginFigure(start, begin);
            sink.AddLine(point(r.right - tr, r.top));
            if tr > 0.0 {
                let seg = arc(point(r.right, r.top + tr), tr);
                sink.AddArc(&seg);
            }
            sink.AddLine(point(r.right, r.bottom - br));
            if br > 0.0 {
                let seg = arc(point(r.right - br, r.bottom), br);
                sink.AddArc(&seg);
            }
            sink.AddLine(point(r.left + bl, r.bottom));
            if bl > 0.0 {
                let seg = arc(point(r.left, r.bottom - bl), bl);
                sink.AddArc(&seg);
            }
            sink.AddLine(point(r.left, r.top + tl));
            if tl > 0.0 {
                let seg = arc(point(r.left + tl, r.top), tl);
                sink.AddArc(&seg);
            }
            match cut_top {
                None => sink.EndFigure(D2D1_FIGURE_END_CLOSED),
                Some((a, _)) => {
                    let a = a.clamp(r.left + tl, r.right - tr);
                    if a > r.left + tl {
                        sink.AddLine(point(a, r.top));
                    }
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                }
            }
            sink.Close().ok()?;
            drop(sink);
            Some(geometry)
        }
    }

    pub(super) fn text_width(&self, text: &str, size: f32, weight: FontWeight) -> f32 {
        self.surface
            .create_font_ex(size, weight, TextAlign::Leading, self.lang.is_rtl())
            .map(|font| self.surface.measure_text_width(text, &font))
            .unwrap_or(0.0)
    }

    pub(super) fn caret_x(
        &self,
        text: &str,
        cursor: usize,
        r: D2D_RECT_F,
        size: f32,
        weight: FontWeight,
        align: TextAlign,
    ) -> f32 {
        let cursor = cursor.min(text.chars().count());
        let full = self.text_width(text, size, weight);
        let prefix = self.text_width(&text_prefix(text, cursor), size, weight);
        match align {
            TextAlign::Center => {
                let cx = (r.left + r.right) * 0.5;
                if self.lang.is_rtl() {
                    cx + full * 0.5 - prefix
                } else {
                    cx - full * 0.5 + prefix
                }
            }
            _ => {
                if self.lang.is_rtl() {
                    r.right - prefix
                } else {
                    r.left + prefix
                }
            }
        }
    }

    pub(super) fn cursor_from_click(
        &self,
        text: &str,
        x: f32,
        r: D2D_RECT_F,
        size: f32,
        weight: FontWeight,
        align: TextAlign,
    ) -> usize {
        let count = text.chars().count();
        let mut best = 0;
        let mut best_dist = f32::INFINITY;
        for i in 0..=count {
            let cx = self.caret_x(text, i, r, size, weight, align);
            let dist = (cx - x).abs();
            if dist < best_dist {
                best_dist = dist;
                best = i;
            }
        }
        best
    }

    pub(super) fn draw_text_caret(&self, x: f32, cy: f32) {
        let color = color_with_alpha(self.tokens.accent, 0.95);
        if let Ok(brush) = self.surface.get_or_create_brush(color) {
            unsafe {
                self.surface.d2d_ctx.DrawLine(
                    D2D_POINT_2F { x, y: cy - 7.5 },
                    D2D_POINT_2F { x, y: cy + 7.5 },
                    &brush,
                    1.5,
                    None,
                );
            }
        }
    }

    pub(super) fn rule(&self, y: f32, x0: f32, x1: f32) {
        let color = if self.tokens.dark {
            HAIRLINE_DARK
        } else {
            HAIRLINE_LIGHT
        };
        if let Ok(brush) = self.surface.get_or_create_brush(color) {
            unsafe {
                self.surface.d2d_ctx.DrawLine(
                    D2D_POINT_2F { x: x0, y },
                    D2D_POINT_2F { x: x1, y },
                    &brush,
                    1.0,
                    None,
                );
            }
        }
    }

    pub(super) fn icon(&self, entry: &Entry, r: D2D_RECT_F) {
        let bitmap = entry
            .icon_source()
            .and_then(|(key, _)| self.icons.get(&key))
            .and_then(Option::as_ref);
        if let Some(bmp) = bitmap {
            self.bitmap(bmp, r);
            return;
        }
        let (cx, cy) = ((r.left + r.right) * 0.5, (r.top + r.bottom) * 0.5);
        let size = (r.right - r.left) * 0.7;
        let drawn = match entry {
            Entry::Task(_) => draw_vec_gear(&self.surface, cx, cy, size, self.tokens.muted),
            Entry::Web(_) | Entry::Calc(_) => {
                draw_vec_search(&self.surface, cx, cy, size, self.tokens.muted)
            }
            // Still loading, or Windows has no icon for it.
            _ => {
                self.chip(r, R_ITEM);
                Ok(())
            }
        };
        if let Err(e) = drawn {
            log_msg(
                LogLevel::Warn,
                "start",
                &format!("Cannot draw a glyph: {e}"),
            );
        }
    }

    pub(super) fn section_title(&self, section: Section) -> &'static str {
        self.lang.t(match section {
            Section::Pinned => "start.pinned",
            Section::Recent => "color_ed.recent",
            Section::AllApps => "start.all_apps",
            Section::Calc => "start.calculator",
            Section::Apps => "start.apps",
            Section::Settings => "settings.title",
            Section::Files => "start.files",
            Section::Web => "spot.tag_web",
        })
    }

    pub(super) fn button(&mut self, r: D2D_RECT_F, label: &str, target: Target) {
        let r = self.mirror(r);
        let shown = self.pressed_rect(target, r);
        let lit = if self.hover == Some(target) { 1.0 } else { 0.0 };
        draw_tile_plate(&self.surface, shown, R_ITEM, &self.tokens, lit, 1.0);
        let top = shown.top + (shown.bottom - shown.top - 18.0) * 0.5;
        self.text(
            label,
            glass_core::T_SECONDARY,
            FontWeight::Medium,
            TextAlign::Center,
            rect(shown.left, top, shown.right - shown.left, 18.0),
            self.tokens.text,
        );
        self.hits.push((r, target));
    }

    /// Paints the whole panel.
    pub(super) fn render(&mut self) {
        self.layers = None;
        self.sync_pill();
        // The guard borrows the context, not the state, so hit rects can be recorded.
        let frame = self.surface.begin_frame_guard();
        self.hits.clear();
        self.draw_below();
        self.draw_pill();
        self.draw_above();
        self.finish(frame);
    }

    /// Paints a frame in which nothing but the highlight has moved.
    pub(super) fn render_highlight(&mut self) {
        self.sync_pill();
        let look = self.hover_look();
        let frame = self.surface.begin_frame_guard();
        let layers = self.layers.take().filter(|l| {
            l.look == look
                && self.surface.snapshot_is_current(&l.below)
                && self.surface.snapshot_is_current(&l.above)
        });
        let layers = match layers.map_or_else(|| self.capture_layers(look), Ok) {
            Ok(layers) => layers,
            Err(e) => {
                log_msg(LogLevel::Warn, "start", &format!("No panel layers: {e}"));
                self.surface.clear_frame();
                self.hits.clear();
                self.draw_below();
                self.draw_pill();
                self.draw_above();
                self.finish(frame);
                return;
            }
        };
        self.surface.draw_snapshot(&layers.below);
        self.draw_pill();
        self.surface.draw_snapshot_over(&layers.above);
        self.layers = Some(layers);
        self.finish(frame);
    }

    /// Paints both layers into the open frame, one after the other, and copies them.
    pub(super) fn capture_layers(&mut self, look: HoverLook) -> windows::core::Result<PanelLayers> {
        self.hits.clear();
        self.draw_below();
        let below = self.surface.capture_frame(self.surface.height_px())?;
        self.surface.clear_frame();
        self.draw_above();
        let above = self.surface.capture_frame(self.surface.height_px())?;
        Ok(PanelLayers { below, above, look })
    }

    pub(super) fn finish(&self, frame: glass_gfx::FrameGuard) {
        if let Err(e) = frame.finish_immediate(&self.surface) {
            log_msg(LogLevel::Warn, "start", &format!("Cannot present: {e}"));
        }
    }

    /// The glass of the panel and the search field.
    pub(super) fn draw_below(&mut self) {
        let panel = rect(0.5, 0.5, self.width - 1.0, self.height - 1.0);
        if self.tokens.dark {
            draw_glass_surface(
                &self.surface,
                panel,
                R_POPOVER,
                GlassSurfaceLevel::Floating,
                &self.tokens,
                1.0,
            );
        } else {
            // A large panel full of small text needs the denser sheet glass on light themes,
            // or a grey window behind turns it muddy.
            self.fill(
                panel,
                R_POPOVER,
                self.tokens.window_glass(SurfaceRole::ModalSheet),
            );
            draw_specular_rim(&self.surface, panel, R_POPOVER, &self.tokens, 1.0);
        }
        self.search_field();
    }

    /// The lists, the buttons and the side column.
    pub(super) fn draw_above(&mut self) {
        let arrived = self.view_spring.value;
        let (dx, dy) = (
            self.view_from.0 * (1.0 - arrived),
            self.view_from.1 * (1.0 - arrived),
        );
        let page_arrived = self.page_spring.value;
        let (pdx, pdy) = if self.view == View::Home {
            (
                self.page_from.0 * (1.0 - page_arrived),
                self.page_from.1 * (1.0 - page_arrived),
            )
        } else {
            (0.0, 0.0)
        };
        let main = self.mirror(rect(
            0.0,
            HEADER_Y - 4.0,
            self.main_w(),
            self.height - HEADER_Y,
        ));
        unsafe {
            self.surface
                .d2d_ctx
                .SetTransform(&Matrix3x2::translation(dx + pdx, dy + pdy));
        }
        {
            let _fade = self.surface.push_opacity_layer(arrived, main);
            if self.view == View::Home && page_arrived < 1.0 {
                let _page_fade = self.surface.push_opacity_layer(page_arrived, main);
                self.draw_home();
            } else {
                match self.view {
                    View::Home => self.draw_home(),
                    View::AllApps => self.draw_all_apps(),
                    View::Search => self.draw_search(),
                }
            }
        }
        unsafe {
            self.surface
                .d2d_ctx
                .SetTransform(&Matrix3x2::translation(dx, dy));
        }
        if self.view == View::Home {
            let _fade = self.surface.push_opacity_layer(arrived, main);
            self.draw_view_toggle_button();
            self.draw_pager();
        }
        unsafe {
            self.surface.d2d_ctx.SetTransform(&Matrix3x2::identity());
        }
        self.draw_side();
        self.draw_toast();
        self.draw_drag_overlay();
    }

    pub(super) fn grid_label(&self, text: &str, cell: D2D_RECT_F) {
        let label = rect(
            cell.left + 6.0,
            cell.top + 51.0,
            (cell.right - cell.left - 12.0).max(1.0),
            32.0,
        );
        if let Ok(brush) = self.surface.get_or_create_brush(self.tokens.text) {
            if let Ok(font) = self.surface.create_font_ex(
                glass_core::T_CAPTION,
                FontWeight::Regular,
                TextAlign::Center,
                self.lang.is_rtl(),
            ) {
                self.surface
                    .draw_text_wrapped_centered_ellipsis(text, &font, label, &brush);
            }
        }
    }

    pub(super) fn bitmap(&self, bmp: &IconBitmap, r: D2D_RECT_F) {
        let src = rect(0.0, 0.0, bmp.width as f32, bmp.height as f32);
        unsafe {
            self.surface.d2d_ctx.DrawBitmap(
                &bmp.bitmap,
                Some(&r),
                1.0,
                D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                Some(&src),
                None,
            );
        }
    }
}
