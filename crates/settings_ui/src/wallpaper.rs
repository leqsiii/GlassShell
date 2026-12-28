//! Wallpaper page: previews, applying, import.

use super::*;

impl SettingsState {
    pub(super) fn refresh_wallpaper_tab(&mut self) {
        self.wp.catalog = list_wallpaper_catalog();
        self.wp.monitors = enumerate_wallpaper_monitors();
        self.wp.current_os = get_current_windows_wallpaper();
        self.wp.fx_cache_bytes = wallpaper_fx_cache_bytes();

        if self
            .config
            .wallpaper
            .previous_windows_wallpaper
            .trim()
            .is_empty()
            && self.config.wallpaper.previous_windows_solid_color.is_none()
        {
            if !self.wp.current_os.wallpaper_path.trim().is_empty() {
                let prev = self.wp.current_os.wallpaper_path.clone();
                self.config.wallpaper.previous_windows_wallpaper = prev.clone();
                self.draft_mgr
                    .committed
                    .config
                    .wallpaper
                    .previous_windows_wallpaper = prev;
            } else {
                let prev_col = Some(self.wp.current_os.solid_color);
                self.config.wallpaper.previous_windows_solid_color = prev_col;
                self.draft_mgr
                    .committed
                    .config
                    .wallpaper
                    .previous_windows_solid_color = prev_col;
            }
        }
        if self.wp.selected_path.is_empty() {
            if !self.config.wallpaper.active_wallpaper.is_empty()
                && std::path::Path::new(&self.config.wallpaper.active_wallpaper).is_file()
            {
                self.wp.selected_path = self.config.wallpaper.active_wallpaper.clone();
            } else if !self.wp.current_os.wallpaper_path.is_empty()
                && std::path::Path::new(&self.wp.current_os.wallpaper_path).is_file()
            {
                self.wp.selected_path = self.wp.current_os.wallpaper_path.clone();
            } else if let Some(first) = self.wp.catalog.first() {
                self.wp.selected_path = first.path.to_string_lossy().to_string();
            }
        }
        if self.wp.selected_monitor_idx > self.wp.monitors.len() {
            self.wp.selected_monitor_idx = 0;
        }
        self.spawn_wallpaper_decode_worker();
    }

    pub(super) fn spawn_wallpaper_decode_worker(&mut self) {
        let tab_gen = self.wp.tab_gen;
        let hwnd_raw = self.hwnd.0 as isize;
        let alive = Arc::clone(&self.alive);
        let hero_path = self.wp.selected_path.clone();
        let dim = self.config.wallpaper.dim_pct;
        let blur = self.config.wallpaper.blur_pct;
        let mut to_decode: Vec<std::path::PathBuf> = Vec::new();
        for item in &self.wp.catalog {
            let k = item.path.to_string_lossy().to_string();
            if !self.wp.thumbs.contains_key(&k) && !self.wp.pending_thumbs.contains(&k) {
                self.wp.pending_thumbs.insert(k);
                to_decode.push(item.path.clone());
            }
        }
        let need_hero = !hero_path.is_empty()
            && !self.wp.hero_bitmap.as_ref().is_some_and(|(p, d, b, _)| {
                p.eq_ignore_ascii_case(&hero_path) && *d == dim && *b == blur
            });
        if to_decode.is_empty() && !need_hero {
            return;
        }
        let _ = std::thread::Builder::new()
            .name("glass-wp-thumbs".into())
            .spawn(move || {
                if need_hero && alive.load(Ordering::Acquire) {
                    if let Some((w, h, bgra, analysis)) = decode_wallpaper_hero_preview_bgra(
                        std::path::Path::new(&hero_path),
                        dim,
                        blur,
                    ) {
                        if let Ok(mut g) = WP_HERO_MAILBOX.lock() {
                            *g = Some(WpHeroDecoded {
                                tab_gen,
                                path: hero_path,
                                dim_pct: dim,
                                blur_pct: blur,
                                width: w,
                                height: h,
                                bgra,
                                analysis,
                            });
                        }
                        if hwnd_raw != 0 {
                            unsafe {
                                let _ = PostMessageW(
                                    HWND(hwnd_raw as *mut _),
                                    WM_APP_WP_HERO_READY,
                                    WPARAM(0),
                                    LPARAM(0),
                                );
                            }
                        }
                    }
                }
                for path in to_decode {
                    if !alive.load(Ordering::Acquire) {
                        break;
                    }
                    if let Some((w, h, bgra)) = decode_wallpaper_thumbnail_bgra(&path) {
                        let analysis = glass_win_shell::analyze_wallpaper_pixels(&bgra, w, h);
                        let path_str = path.to_string_lossy().to_string();
                        if let Ok(mut q) = WP_THUMB_MAILBOX.lock() {
                            let was_empty = q.is_empty();
                            q.push(WpThumbDecoded {
                                tab_gen,
                                path: path_str,
                                width: w,
                                height: h,
                                bgra,
                                analysis,
                            });
                            if was_empty && hwnd_raw != 0 {
                                unsafe {
                                    let _ = PostMessageW(
                                        HWND(hwnd_raw as *mut _),
                                        WM_APP_WP_THUMB_READY,
                                        WPARAM(0),
                                        LPARAM(0),
                                    );
                                }
                            }
                        }
                    }
                }
            });
    }

    pub(super) fn spawn_wallpaper_hero_decode(&mut self) {
        let hero_path = self.wp.selected_path.clone();
        if hero_path.is_empty() {
            return;
        }
        let dim = self.config.wallpaper.dim_pct;
        let blur = self.config.wallpaper.blur_pct;
        if self.wp.hero_bitmap.as_ref().is_some_and(|(p, d, b, _)| {
            p.eq_ignore_ascii_case(&hero_path) && *d == dim && *b == blur
        }) {
            return;
        }
        let tab_gen = self.wp.tab_gen;
        let hwnd_raw = self.hwnd.0 as isize;
        let alive = Arc::clone(&self.alive);
        let _ = std::thread::Builder::new()
            .name("glass-wp-hero".into())
            .spawn(move || {
                if !alive.load(Ordering::Acquire) {
                    return;
                }
                if let Some((w, h, bgra, analysis)) =
                    decode_wallpaper_hero_preview_bgra(std::path::Path::new(&hero_path), dim, blur)
                {
                    if let Ok(mut g) = WP_HERO_MAILBOX.lock() {
                        *g = Some(WpHeroDecoded {
                            tab_gen,
                            path: hero_path,
                            dim_pct: dim,
                            blur_pct: blur,
                            width: w,
                            height: h,
                            bgra,
                            analysis,
                        });
                    }
                    if hwnd_raw != 0 {
                        unsafe {
                            let _ = PostMessageW(
                                HWND(hwnd_raw as *mut _),
                                WM_APP_WP_HERO_READY,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                    }
                }
            });
    }

    pub(super) fn selected_wallpaper_monitor(&self) -> Option<String> {
        self.wp
            .selected_monitor_idx
            .checked_sub(1)
            .and_then(|i| self.wp.monitors.get(i))
            .map(|m| m.device_id.clone())
    }

    /// Puts a picture into the draft. Apply Changes sends it to Windows.
    pub(super) fn choose_wallpaper(&mut self, path: &std::path::Path) {
        self.wp.selected_path = path.to_string_lossy().to_string();
        let choice = WallpaperChoice {
            picture: Some(self.wp.selected_path.clone()),
            monitor: self.selected_wallpaper_monitor(),
            ..WallpaperChoice::default()
        };
        choice.record(&mut self.config.wallpaper);
        self.spawn_wallpaper_hero_decode();
        self.on_draft_mutated();
    }

    pub(super) fn spawn_wallpaper_apply(
        &mut self,
        src: std::path::PathBuf,
        monitor_id: Option<String>,
    ) {
        let wp = self.config.wallpaper.clone();
        self.spawn_wallpaper_job("wp.applied", move || {
            let ready = prepare_wallpaper_for_apply(&src, wp.dim_pct, wp.blur_pct)?;
            apply_wallpaper_picture(&ready, monitor_id.as_deref(), wp.fit)?;
            let accent = wp
                .auto_accent_from_wallpaper
                .then(|| extract_accent_from_wallpaper_file(&src))
                .flatten()
                .map(|(rgb, _)| rgb);
            Ok(WpApplied {
                choice: WallpaperChoice {
                    picture: Some(src.to_string_lossy().to_string()),
                    monitor: monitor_id,
                    look: Some((wp.fit, wp.dim_pct, wp.blur_pct)),
                    solid: None,
                },
                accent,
            })
        });
    }

    pub(super) fn spawn_wallpaper_restore(&mut self) {
        let wp = self.config.wallpaper.clone();
        self.spawn_wallpaper_job("wp.restored_prev", move || {
            restore_previous_wallpaper(&wp)?;
            let prev = wp.previous_windows_wallpaper.trim();
            let picture = std::path::Path::new(prev)
                .is_file()
                .then(|| prev.to_string());
            Ok(WpApplied {
                choice: WallpaperChoice {
                    solid: wp
                        .previous_windows_solid_color
                        .filter(|_| picture.is_none()),
                    picture,
                    ..WallpaperChoice::default()
                },
                accent: None,
            })
        });
    }

    pub(super) fn spawn_wallpaper_job(
        &mut self,
        done_key: &'static str,
        job: impl FnOnce() -> Result<WpApplied, String> + Send + 'static,
    ) {
        if self.wp.busy {
            return;
        }
        let session_gen = self.session_gen;
        let hwnd_raw = self.hwnd.0 as isize;
        self.wp.busy = true;
        let spawned = std::thread::Builder::new()
            .name("glass-wp-apply".into())
            .spawn(move || {
                let result = job();
                if let Ok(mut g) = WP_APPLY_MAILBOX.lock() {
                    *g = Some(WpApplyDone {
                        session_gen,
                        done_key,
                        result,
                    });
                }
                if hwnd_raw != 0 {
                    unsafe {
                        let _ = PostMessageW(
                            HWND(hwnd_raw as *mut _),
                            WM_APP_WP_APPLY_DONE,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            });
        if let Err(e) = spawned {
            self.wp.busy = false;
            self.status_msg = e.to_string();
        }
    }

    pub(super) fn spawn_wallpaper_import(&mut self, files: Vec<std::path::PathBuf>) {
        if files.is_empty() || self.wp.busy {
            return;
        }
        let session_gen = self.session_gen;
        let hwnd_raw = self.hwnd.0 as isize;
        self.wp.busy = true;
        let _ = std::thread::Builder::new()
            .name("glass-wp-import".into())
            .spawn(move || {
                let mut imported = 0usize;
                let mut last_path = None;
                let mut first_err = None;
                for f in files {
                    match import_custom_wallpaper(&f) {
                        Ok(dest) => {
                            imported += 1;
                            last_path = Some(dest);
                        }
                        Err(e) => {
                            if first_err.is_none() {
                                first_err = Some(e);
                            }
                        }
                    }
                }
                if let Ok(mut g) = WP_IMPORT_MAILBOX.lock() {
                    *g = Some(WpImportDone {
                        session_gen,
                        imported,
                        last_path,
                        error: first_err,
                    });
                }
                if hwnd_raw != 0 {
                    unsafe {
                        let _ = PostMessageW(
                            HWND(hwnd_raw as *mut _),
                            WM_APP_WP_IMPORT_DONE,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            });
    }
}
