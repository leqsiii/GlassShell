use crate::model::{DockItemKind, DockLayoutMetrics, DockModel};
use glass_core::{BoundedLruCache, MemoryBudget, PerformanceConfig};
use glass_gfx::{
    color_with_alpha, draw_calendar_squircle_r, draw_launchpad_squircle_r, draw_search_squircle_r,
    draw_specular_rim, draw_speech_tooltip_themed, draw_start_squircle_r, DesignTokens, GfxSurface,
    IconBitmap,
};
use glass_win_shell::{ComApartmentGuard, LocalDateTime, WindowSnapshot};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ELLIPSE, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_ROUNDED_RECT,
};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

enum DockIconJobKind {
    RecycleBin,
    Hwnd(isize, String),
    Path(String),
}

struct DockIconJob {
    key: String,
    kind: DockIconJobKind,
    px: u32,
}

struct DockIconResult {
    key: String,
    from_hwnd: bool,
    raw: Option<(u32, u32, Vec<u8>)>,
}

struct DockIconWorker {
    tx: Sender<DockIconJob>,
    ready: Arc<Mutex<Vec<DockIconResult>>>,
    alive: Arc<AtomicBool>,
}

impl DockIconWorker {
    fn start(notify_hwnd: isize, notify_msg: u32) -> Self {
        let (tx, rx) = mpsc::channel::<DockIconJob>();
        let ready = Arc::new(Mutex::new(Vec::<DockIconResult>::new()));
        let alive = Arc::new(AtomicBool::new(true));
        let ready_bg = Arc::clone(&ready);
        let alive_bg = Arc::clone(&alive);

        let _ = thread::Builder::new()
            .name("glass-dock-icons".into())
            .spawn(move || {
                // Initialize STA COM once for IShellItemImageFactory / SHGetFileInfoW.
                let _com = ComApartmentGuard::init_sta().ok();
                while let Ok(job) = rx.recv() {
                    if !alive_bg.load(Ordering::Acquire) {
                        break;
                    }
                    let (from_hwnd, raw) = match job.kind {
                        DockIconJobKind::RecycleBin => {
                            (false, glass_win_shell::extract_recycle_bin_icon(job.px))
                        }
                        DockIconJobKind::Hwnd(hwnd, exe) => (
                            true,
                            glass_win_shell::extract_icon_from_hwnd(hwnd, &exe, job.px),
                        ),
                        DockIconJobKind::Path(path) => (
                            false,
                            glass_win_shell::extract_icon_from_path(&path, job.px),
                        ),
                    };
                    if !alive_bg.load(Ordering::Acquire) {
                        break;
                    }
                    let should_post = if let Ok(mut q) = ready_bg.lock() {
                        let was_empty = q.is_empty();
                        q.push(DockIconResult {
                            key: job.key,
                            from_hwnd,
                            raw,
                        });
                        was_empty
                    } else {
                        false
                    };
                    if should_post && notify_hwnd != 0 && notify_msg != 0 {
                        unsafe {
                            let _ = PostMessageW(
                                HWND(notify_hwnd as *mut _),
                                notify_msg,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                    }
                }
            });

        Self { tx, ready, alive }
    }
}

impl Drop for DockIconWorker {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::Release);
    }
}

pub struct DockRenderer {
    icon_cache: BoundedLruCache<String, Option<IconBitmap>>,
    failed_icon_retries: HashMap<String, (Instant, u8)>,
    in_flight_icons: HashSet<String>,
    icon_worker: Option<DockIconWorker>,
    minimized_thumbs: HashMap<isize, IconBitmap>,
    icon_extract_px: u32,
    last_budget: MemoryBudget,
}

impl DockRenderer {
    pub fn new() -> Self {
        let budget = PerformanceConfig::default().memory_budget();
        Self {
            icon_cache: BoundedLruCache::new(
                budget.dock_icon_max_entries,
                budget.dock_icon_max_bytes,
                Some(Duration::from_secs(budget.cache_ttl_secs)),
            ),
            failed_icon_retries: HashMap::new(),
            in_flight_icons: HashSet::new(),
            icon_worker: None,
            minimized_thumbs: HashMap::new(),
            icon_extract_px: budget.icon_extract_px,
            last_budget: budget,
        }
    }

    /// Clears GPU-bound `ID2D1Bitmap1` caches after Direct2D device-lost recovery so
    /// icons re-upload cleanly onto the new `ID2D1DeviceContext`.
    pub fn clear_gpu_bitmaps(&mut self) {
        self.icon_cache.clear();
        self.minimized_thumbs.clear();
        self.in_flight_icons.clear();
    }

    pub fn update_memory_budget(&mut self, budget: MemoryBudget) {
        if budget == self.last_budget {
            return;
        }
        self.last_budget = budget;
        self.icon_extract_px = budget.icon_extract_px;
        self.icon_cache.set_limits(
            budget.dock_icon_max_entries,
            budget.dock_icon_max_bytes,
            Some(Duration::from_secs(budget.cache_ttl_secs)),
        );
    }

    /// Expires TTL entries and prunes failed-retry / minimized-thumbnail maps for closed apps.
    pub fn prune_caches(&mut self, active_icon_keys: &[&str]) {
        self.icon_cache.prune_expired();
        self.failed_icon_retries
            .retain(|k, _| active_icon_keys.contains(&k.as_str()));
        if self.failed_icon_retries.len() > 64 {
            self.failed_icon_retries.clear();
        }
        if self.failed_icon_retries.is_empty() {
            self.failed_icon_retries.shrink_to_fit();
        }
        if self.minimized_thumbs.is_empty() {
            self.minimized_thumbs.shrink_to_fit();
        }
    }

    pub fn store_minimized_snapshot(
        &mut self,
        surface: &GfxSurface,
        hwnd: isize,
        snap: &WindowSnapshot,
    ) {
        if let Ok(bmp) = surface.create_icon_bitmap(snap.width, snap.height, &snap.bgra) {
            if self.minimized_thumbs.len() >= 16 {
                if let Some(&old_key) = self.minimized_thumbs.keys().next() {
                    self.minimized_thumbs.remove(&old_key);
                }
            }
            self.minimized_thumbs.insert(hwnd, bmp);
        }
    }

    pub fn prune_minimized_thumbs(&mut self, active_min_hwnds: &[isize]) {
        self.minimized_thumbs
            .retain(|k, _| active_min_hwnds.contains(k));
    }

    /// Uploads any background-decoded icons to GPU memory. Returns `true` if at least one icon changed.
    pub fn drain_ready_icons(&mut self, surface: &GfxSurface) -> bool {
        let Some(ref worker) = self.icon_worker else {
            return false;
        };
        let batch: Vec<DockIconResult> = worker
            .ready
            .lock()
            .map(|mut q| std::mem::take(&mut *q))
            .unwrap_or_default();
        if batch.is_empty() {
            return false;
        }
        let mut any_uploaded = false;
        for res in batch {
            self.in_flight_icons.remove(&res.key);
            let bmp = res
                .raw
                .and_then(|(w, h, data)| surface.create_icon_bitmap(w, h, &data).ok());
            if let Some(ref b) = bmp {
                self.failed_icon_retries.remove(&res.key);
                let byte_est = (b.width as usize)
                    .saturating_mul(b.height as usize)
                    .saturating_mul(4)
                    .max(64);
                self.icon_cache.insert(res.key, bmp, byte_est);
                any_uploaded = true;
            } else if res.from_hwnd {
                let entry = self
                    .failed_icon_retries
                    .entry(res.key.clone())
                    .or_insert((Instant::now(), 0));
                entry.0 = Instant::now();
                entry.1 = entry.1.saturating_add(1);
                if entry.1 >= 3 {
                    self.icon_cache.insert(res.key, None, 64);
                }
            } else {
                self.icon_cache.insert(res.key, None, 64);
            }
        }
        any_uploaded
    }

    pub fn ensure_icons_loaded(
        &mut self,
        surface: &GfxSurface,
        model: &DockModel,
        notify_hwnd: HWND,
        notify_msg: u32,
    ) {
        let budget = model.config.performance.memory_budget();
        self.update_memory_budget(budget);
        self.drain_ready_icons(surface);
        let extract_px = self.icon_extract_px;

        for item in &model.items {
            if item.is_separator() || item.icon_key.is_empty() {
                continue;
            }
            if self.in_flight_icons.contains(&item.icon_key) {
                continue;
            }
            if let Some(cached) = self.icon_cache.get(&item.icon_key) {
                if cached.is_some() {
                    continue;
                }
                if let Some(&(last_try, retries)) = self.failed_icon_retries.get(&item.icon_key) {
                    if item.primary_hwnd().is_none()
                        || retries >= 3
                        || last_try.elapsed() < Duration::from_secs(2)
                    {
                        continue;
                    }
                } else {
                    continue;
                }
            } else if let Some(&(last_try, retries)) = self.failed_icon_retries.get(&item.icon_key)
            {
                if item.primary_hwnd().is_none()
                    || retries >= 3
                    || last_try.elapsed() < Duration::from_secs(2)
                {
                    continue;
                }
            }

            let kind = if item.icon_key == "sys:recycle_bin" {
                DockIconJobKind::RecycleBin
            } else if let Some(hwnd) = item.primary_hwnd() {
                let exe = item
                    .windows
                    .first()
                    .map(|w| w.exe_path.clone())
                    .unwrap_or_else(|| item.icon_key.clone());
                DockIconJobKind::Hwnd(hwnd, exe)
            } else {
                DockIconJobKind::Path(item.icon_key.clone())
            };

            let worker = self
                .icon_worker
                .get_or_insert_with(|| DockIconWorker::start(notify_hwnd.0 as isize, notify_msg));
            if worker
                .tx
                .send(DockIconJob {
                    key: item.icon_key.clone(),
                    kind,
                    px: extract_px,
                })
                .is_ok()
            {
                self.in_flight_icons.insert(item.icon_key.clone());
            }
        }
    }

    pub fn draw(
        &mut self,
        surface: &GfxSurface,
        model: &DockModel,
        metrics: &DockLayoutMetrics,
        notify_hwnd: HWND,
        notify_msg: u32,
        effective_blur: bool,
    ) -> Result<()> {
        self.ensure_icons_loaded(surface, model, notify_hwnd, notify_msg);

        let ctx = &surface.d2d_ctx;
        let theme = &model.config.theme;
        let tokens = DesignTokens::from_theme_with_system(
            theme,
            &model.config.animations,
            theme.dark_mode,
            false,
            !effective_blur,
        );
        let radius = tokens.radii.for_dock(
            theme.dock_sync_radius,
            model.config.dock.corner_radius,
            metrics.pill_height,
        );
        let now = model
            .items
            .iter()
            .any(|it| matches!(it.kind, DockItemKind::Calendar))
            .then(LocalDateTime::now);

        let frame = surface.begin_frame_guard();

        unsafe {
            // 1. Liquid Glass Capsule Pill + soft floating ambient shadow
            let pill_rect = D2D_RECT_F {
                left: metrics.pill_left,
                top: metrics.pill_top,
                right: metrics.pill_left + metrics.pill_width,
                bottom: metrics.pill_top + metrics.pill_height,
            };
            let rounded_pill = D2D1_ROUNDED_RECT {
                rect: pill_rect,
                radiusX: radius,
                radiusY: radius,
            };

            // Clean translucent pill without heavy multi-layer outer drop shadows
            let fill_alpha = if effective_blur {
                (theme.glass_opacity * 0.20).clamp(0.06, 0.30)
            } else {
                (theme.glass_opacity * 0.68).clamp(0.16, 0.74)
            };

            let (top_color, mid_color, bottom_color) = if theme.dark_mode {
                (
                    D2D1_COLOR_F {
                        r: 0.22,
                        g: 0.24,
                        b: 0.31,
                        a: (fill_alpha * 1.04).min(0.46),
                    },
                    D2D1_COLOR_F {
                        r: 0.11,
                        g: 0.13,
                        b: 0.18,
                        a: (fill_alpha * 0.84).clamp(0.05, 0.40),
                    },
                    D2D1_COLOR_F {
                        r: 0.05,
                        g: 0.06,
                        b: 0.10,
                        a: (fill_alpha * 0.76).clamp(0.04, 0.38),
                    },
                )
            } else {
                (
                    D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: (fill_alpha * 1.04).min(0.54),
                    },
                    D2D1_COLOR_F {
                        r: 0.94,
                        g: 0.95,
                        b: 0.98,
                        a: (fill_alpha * 0.84).clamp(0.08, 0.46),
                    },
                    D2D1_COLOR_F {
                        r: 0.88,
                        g: 0.91,
                        b: 0.96,
                        a: (fill_alpha * 0.76).clamp(0.06, 0.42),
                    },
                )
            };

            if let Ok(grad_brush) = surface.get_or_create_vertical_gradient3(
                top_color,
                0.38,
                mid_color,
                bottom_color,
                pill_rect.top,
                pill_rect.bottom,
            ) {
                ctx.FillRoundedRectangle(&rounded_pill, &grad_brush);
            } else {
                let fill_brush = surface.get_or_create_brush(bottom_color)?;
                ctx.FillRoundedRectangle(&rounded_pill, &fill_brush);
            }

            // Inner top liquid-glass convex sheen + 1.0 DIP vertical-gradient specular rim
            let sheen_bot = pill_rect.top + metrics.pill_height * 0.42;
            if let Ok(sheen_b) = surface.get_or_create_vertical_gradient(
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: if theme.dark_mode { 0.065 } else { 0.14 },
                },
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.0,
                },
                pill_rect.top + 1.0,
                sheen_bot,
            ) {
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: pill_rect.left + 1.5,
                            top: pill_rect.top + 1.0,
                            right: pill_rect.right - 1.5,
                            bottom: sheen_bot,
                        },
                        radiusX: (radius - 1.0).max(2.0),
                        radiusY: (radius - 1.0).max(2.0),
                    },
                    &sheen_b,
                );
            }
            let rim_brush = surface.get_or_create_brush(tokens.border)?;
            draw_specular_rim(surface, pill_rect, radius, &tokens, 1.0);

            // 2. Separators, Icons & Running Dots
            let sep_brush = surface.get_or_create_brush(tokens.divider)?;

            let dot_brush_running = surface.get_or_create_brush(color_with_alpha(
                tokens.text,
                if theme.dark_mode { 0.54 } else { 0.48 },
            ))?;

            let dot_brush_active =
                surface.get_or_create_brush(color_with_alpha(tokens.accent, 0.98))?;
            let dot_brush_active_halo =
                surface.get_or_create_brush(color_with_alpha(tokens.accent, 0.24))?;

            let fallback_bg_brush =
                surface.get_or_create_brush(color_with_alpha(tokens.surface_elevated, 0.92))?;

            let edge_padding = (metrics.pill_height - model.config.dock.icon_size) * 0.5;
            let base_inner_r = crate::model::concentric_inner_radius(
                radius,
                edge_padding,
                model.config.dock.icon_size,
            );

            let drag_item_idx = model
                .dragging_pinned_idx
                .and_then(|pi| model.item_index_for_pinned(pi));

            for (i, item) in model.items.iter().enumerate() {
                if item.is_separator() {
                    if Some(i) == drag_item_idx {
                        continue;
                    }
                    let inset = 10.0_f32.min((metrics.pill_height * 0.24).max(4.0));
                    let top = metrics.pill_top + inset;
                    let bottom = (metrics.pill_top + metrics.pill_height - inset).max(top + 4.0);
                    let sep_rect = D2D_RECT_F {
                        left: item.layout_cx - 0.75,
                        top,
                        right: item.layout_cx + 0.75,
                        bottom,
                    };
                    let sep_rr = D2D1_ROUNDED_RECT {
                        rect: sep_rect,
                        radiusX: 0.75,
                        radiusY: 0.75,
                    };
                    if tokens.effects.high_contrast {
                        let hc_sep = D2D1_COLOR_F {
                            a: 0.90,
                            ..tokens.text
                        };
                        if let Ok(hc_b) = surface.get_or_create_brush(hc_sep) {
                            ctx.FillRoundedRectangle(&sep_rr, &hc_b);
                        } else {
                            ctx.FillRoundedRectangle(&sep_rr, &sep_brush);
                        }
                    } else {
                        let (sep_edge, sep_mid) = if tokens.dark {
                            (
                                D2D1_COLOR_F {
                                    r: 1.0,
                                    g: 1.0,
                                    b: 1.0,
                                    a: 0.12,
                                },
                                D2D1_COLOR_F {
                                    r: 1.0,
                                    g: 1.0,
                                    b: 1.0,
                                    a: 0.42,
                                },
                            )
                        } else {
                            (
                                D2D1_COLOR_F {
                                    r: 0.08,
                                    g: 0.10,
                                    b: 0.14,
                                    a: 0.10,
                                },
                                D2D1_COLOR_F {
                                    r: 0.08,
                                    g: 0.10,
                                    b: 0.14,
                                    a: 0.34,
                                },
                            )
                        };
                        if let Ok(sep_gb) = surface.get_or_create_vertical_gradient3(
                            sep_edge, 0.5, sep_mid, sep_edge, top, bottom,
                        ) {
                            ctx.FillRoundedRectangle(&sep_rr, &sep_gb);
                        } else if let Ok(fb) = surface.get_or_create_brush(sep_mid) {
                            ctx.FillRoundedRectangle(&sep_rr, &fb);
                        } else {
                            ctx.FillRoundedRectangle(&sep_rr, &sep_brush);
                        }
                    }
                    continue;
                }

                let is_pressed = model.pressed_index == Some(i) && tokens.motion.enabled;
                let sz = item.layout_size * if is_pressed { 0.93 } else { 1.0 };
                let icon_r = (base_inner_r * (sz / model.config.dock.icon_size.max(1.0)))
                    .clamp(4.0, (sz * 0.36).max(4.0));
                let center_y = item.layout_bottom - item.layout_size * 0.5;
                let left = item.layout_cx - sz * 0.5;
                let top = center_y - sz * 0.5;
                let dest = D2D_RECT_F {
                    left,
                    top,
                    right: left + sz,
                    bottom: top + sz,
                };

                if Some(i) == drag_item_idx {
                    if let Ok(slot_b) =
                        surface.get_or_create_brush(color_with_alpha(tokens.border, 0.36))
                    {
                        ctx.DrawRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: dest,
                                radiusX: icon_r,
                                radiusY: icon_r,
                            },
                            &slot_b,
                            1.2,
                            None,
                        );
                    }
                    continue;
                }

                match item.kind {
                    DockItemKind::StartMenu => {
                        let _ = draw_start_squircle_r(surface, dest, icon_r);
                    }
                    DockItemKind::Launchpad => {
                        let _ = draw_launchpad_squircle_r(surface, dest, icon_r);
                    }
                    DockItemKind::Search => {
                        let _ = draw_search_squircle_r(surface, dest, icon_r);
                    }
                    DockItemKind::Calendar => {
                        if let Some(ref dt) = now {
                            let _ = draw_calendar_squircle_r(
                                surface,
                                dest,
                                dt.month_short,
                                dt.day,
                                icon_r,
                            );
                        }
                    }
                    DockItemKind::MinimizedWindow { hwnd, .. } => {
                        // Landscape mini-window preview card + crisp app badge in bottom-right corner (Screenshot 1)
                        let card_h = sz * 0.72;
                        let card_w = sz * 0.96;
                        let card_left = item.layout_cx - card_w * 0.5;
                        let card_top = item.layout_bottom - card_h - sz * 0.10;
                        let card_rect = D2D_RECT_F {
                            left: card_left,
                            top: card_top,
                            right: card_left + card_w,
                            bottom: card_top + card_h,
                        };
                        let card_rr = D2D1_ROUNDED_RECT {
                            rect: card_rect,
                            radiusX: 5.5,
                            radiusY: 5.5,
                        };

                        if let Some(thumb) = self.minimized_thumbs.get(&hwnd) {
                            let src = D2D_RECT_F {
                                left: 0.0,
                                top: 0.0,
                                right: thumb.width as f32,
                                bottom: thumb.height as f32,
                            };
                            ctx.DrawBitmap(
                                &thumb.bitmap,
                                Some(&card_rect),
                                1.0,
                                D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                                Some(&src),
                                None,
                            );
                            ctx.DrawRoundedRectangle(&card_rr, &rim_brush, 1.0, None);
                        } else {
                            // Sleek miniature window fallback
                            let min_bg = surface
                                .get_or_create_brush(color_with_alpha(tokens.bg_primary, 0.94))?;
                            ctx.FillRoundedRectangle(&card_rr, &min_bg);
                            ctx.DrawRoundedRectangle(&card_rr, &rim_brush, 1.0, None);
                            // Mini window dots in top-left of card
                            let dot_colors = [
                                D2D1_COLOR_F {
                                    r: 1.0,
                                    g: 0.37,
                                    b: 0.34,
                                    a: 0.9,
                                },
                                D2D1_COLOR_F {
                                    r: 1.0,
                                    g: 0.74,
                                    b: 0.18,
                                    a: 0.9,
                                },
                                D2D1_COLOR_F {
                                    r: 0.16,
                                    g: 0.79,
                                    b: 0.25,
                                    a: 0.9,
                                },
                            ];
                            for (di, dc) in dot_colors.iter().enumerate() {
                                if let Ok(db) = surface.get_or_create_brush(*dc) {
                                    ctx.FillEllipse(
                                        &D2D1_ELLIPSE {
                                            point: D2D_POINT_2F {
                                                x: card_left + 6.0 + di as f32 * 5.0,
                                                y: card_top + 6.0,
                                            },
                                            radiusX: 1.6,
                                            radiusY: 1.6,
                                        },
                                        &db,
                                    );
                                }
                            }
                        }

                        // Mini app icon badge overlapping bottom-right corner
                        if let Some(Some(badge_bmp)) = self.icon_cache.get(&item.icon_key) {
                            let badge_sz = (sz * 0.44).clamp(18.0, 38.0);
                            let b_right = card_rect.right + 2.0;
                            let b_bottom = item.layout_bottom;
                            let badge_dest = D2D_RECT_F {
                                left: b_right - badge_sz,
                                top: b_bottom - badge_sz,
                                right: b_right,
                                bottom: b_bottom,
                            };
                            let b_src = D2D_RECT_F {
                                left: 0.0,
                                top: 0.0,
                                right: badge_bmp.width as f32,
                                bottom: badge_bmp.height as f32,
                            };
                            ctx.DrawBitmap(
                                &badge_bmp.bitmap,
                                Some(&badge_dest),
                                1.0,
                                D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                                Some(&b_src),
                                None,
                            );
                        }
                    }
                    _ => {
                        if let Some(Some(icon_bmp)) = self.icon_cache.get(&item.icon_key) {
                            let src = D2D_RECT_F {
                                left: 0.0,
                                top: 0.0,
                                right: icon_bmp.width as f32,
                                bottom: icon_bmp.height as f32,
                            };
                            ctx.DrawBitmap(
                                &icon_bmp.bitmap,
                                Some(&dest),
                                1.0,
                                D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                                Some(&src),
                                None,
                            );
                        } else {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: dest,
                                    radiusX: icon_r,
                                    radiusY: icon_r,
                                },
                                &fallback_bg_brush,
                            );
                        }
                    }
                }

                // Refined macOS running/active indicators: delicate frosted dot for background apps,
                // luminous accent capsule with soft ambient halo for the active foreground app.
                if model.config.dock.show_running_indicators
                    && item.is_running()
                    && !matches!(item.kind, DockItemKind::MinimizedWindow { .. })
                {
                    let dot_y = metrics.pill_top + metrics.pill_height - 4.2;
                    if item.is_active() {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F {
                                    left: item.layout_cx - 5.2,
                                    top: dot_y - 3.0,
                                    right: item.layout_cx + 5.2,
                                    bottom: dot_y + 3.0,
                                },
                                radiusX: 3.0,
                                radiusY: 3.0,
                            },
                            &dot_brush_active_halo,
                        );
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F {
                                    left: item.layout_cx - 3.8,
                                    top: dot_y - 1.8,
                                    right: item.layout_cx + 3.8,
                                    bottom: dot_y + 1.8,
                                },
                                radiusX: 1.8,
                                radiusY: 1.8,
                            },
                            &dot_brush_active,
                        );
                    } else {
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F {
                                    x: item.layout_cx,
                                    y: dot_y,
                                },
                                radiusX: 1.85,
                                radiusY: 1.85,
                            },
                            &dot_brush_running,
                        );
                    }
                }
            }

            // Render actively dragged Dock icon floating smoothly under cursor above all neighbors
            if let (Some(di), Some(cx_raw)) = (drag_item_idx, model.drag_cursor_x) {
                if let Some(drag_item) = model.items.get(di) {
                    let cx = cx_raw.clamp(
                        metrics.pill_left + 12.0,
                        metrics.pill_left + metrics.pill_width - 12.0,
                    );
                    if drag_item.is_separator() {
                        if let Ok(b) =
                            surface.get_or_create_brush(color_with_alpha(tokens.accent, 0.92))
                        {
                            ctx.DrawLine(
                                D2D_POINT_2F {
                                    x: cx,
                                    y: metrics.pill_top + 9.0,
                                },
                                D2D_POINT_2F {
                                    x: cx,
                                    y: metrics.pill_top + metrics.pill_height - 9.0,
                                },
                                &b,
                                2.0,
                                None,
                            );
                        }
                    } else {
                        let sz = (drag_item.layout_size * 1.06).max(model.config.dock.icon_size);
                        let icon_r = (base_inner_r * (sz / model.config.dock.icon_size.max(1.0)))
                            .clamp(4.0, (sz * 0.36).max(4.0));
                        let bottom = drag_item.layout_bottom - 6.0;
                        let left = cx - sz * 0.5;
                        let dest = D2D_RECT_F {
                            left,
                            top: bottom - sz,
                            right: left + sz,
                            bottom,
                        };
                        if let Some(Some(icon_bmp)) = self.icon_cache.get(&drag_item.icon_key) {
                            let src = D2D_RECT_F {
                                left: 0.0,
                                top: 0.0,
                                right: icon_bmp.width as f32,
                                bottom: icon_bmp.height as f32,
                            };
                            ctx.DrawBitmap(
                                &icon_bmp.bitmap,
                                Some(&dest),
                                0.94,
                                D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                                Some(&src),
                                None,
                            );
                        } else {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: dest,
                                    radiusX: icon_r,
                                    radiusY: icon_r,
                                },
                                &fallback_bg_brush,
                            );
                        }
                    }
                }
            }

            // Drag-and-drop glowing accent border + insertion line when dropping an app from Desktop
            if let Some(drop_x) = model.drop_indicator_x() {
                if let Ok(drop_rim) =
                    surface.get_or_create_brush(color_with_alpha(tokens.accent, 0.85))
                {
                    ctx.DrawRoundedRectangle(&rounded_pill, &drop_rim, 2.0, None);
                    let line_top = metrics.pill_top + 10.0;
                    let line_bot = metrics.pill_top + metrics.pill_height - 10.0;
                    ctx.DrawRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: drop_x - 1.5,
                                top: line_top,
                                right: drop_x + 1.5,
                                bottom: line_bot,
                            },
                            radiusX: 1.5,
                            radiusY: 1.5,
                        },
                        &drop_rim,
                        1.0,
                        None,
                    );
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: drop_x - 1.5,
                                top: line_top,
                                right: drop_x + 1.5,
                                bottom: line_bot,
                            },
                            radiusX: 1.5,
                            radiusY: 1.5,
                        },
                        &drop_rim,
                    );
                }
            }

            // 3. Speech-bubble Tooltip with downward pointer (`▼`) matching Screenshot 1
            //    Shown while waiting for the DWM preview delay; suppressed once the DWM strip is actually visible!
            let alpha = model.tooltip_alpha.value.clamp(0.0, 1.0);
            if model.config.dock.show_tooltips
                && !model.preview_visible
                && model.drop_hover_x.is_none()
                && model.dragging_pinned_idx.is_none()
                && alpha > 0.01
            {
                if let Some(idx) = model.tooltip_index {
                    if let Some(item) = model.items.get(idx) {
                        if !item.label.is_empty() && !item.is_separator() {
                            let arrow_tip_y =
                                (item.layout_bottom - item.layout_size - 6.0).max(36.0);
                            let _ = draw_speech_tooltip_themed(
                                surface,
                                item.layout_cx,
                                arrow_tip_y,
                                &item.label,
                                &tokens,
                                alpha,
                            );
                        }
                    }
                }
            }
        }

        frame.finish_immediate(surface)
    }
}

impl Default for DockRenderer {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prune_caches_evicts_stale_retry_keys_and_preserves_active() {
        let mut r = DockRenderer::new();
        r.failed_icon_retries
            .insert("active.exe".into(), (Instant::now(), 2));
        r.failed_icon_retries
            .insert("closed.exe".into(), (Instant::now(), 3));
        r.prune_caches(&["active.exe"]);
        assert_eq!(
            r.failed_icon_retries.get("active.exe").map(|v| v.1),
            Some(2)
        );
        assert!(!r.failed_icon_retries.contains_key("closed.exe"));
    }
}
