//! Weather for the widgets.

use super::*;

impl WidgetsHost {
    pub(super) fn resolve_widget_weather_target<'a>(
        &'a self,
        inst: &'a WidgetInstance,
    ) -> (Option<(f64, f64)>, &'a str, bool) {
        let wcfg = &self.config.topbar.weather;
        let use_f = inst.use_fahrenheit.unwrap_or(wcfg.use_fahrenheit);
        if let (Some(lat), Some(lon)) = (inst.weather_lat_override, inst.weather_lon_override) {
            if lat.is_finite() && lon.is_finite() {
                let name = if inst.city_override.trim().is_empty() {
                    wcfg.city_name.as_str()
                } else {
                    inst.city_override.as_str()
                };
                return (Some((lat, lon)), name, use_f);
            }
        }
        if !inst.city_override.trim().is_empty() {
            if let Some(saved) = wcfg
                .saved_cities
                .iter()
                .find(|c| c.name.eq_ignore_ascii_case(inst.city_override.trim()))
            {
                if saved.latitude.is_finite() && saved.longitude.is_finite() {
                    return (
                        Some((saved.latitude, saved.longitude)),
                        saved.name.as_str(),
                        use_f,
                    );
                }
            }
        }
        let coords = if !wcfg.city_name.trim().is_empty()
            && wcfg.latitude.is_finite()
            && wcfg.longitude.is_finite()
        {
            Some((wcfg.latitude, wcfg.longitude))
        } else {
            None
        };
        let name = if inst.city_override.trim().is_empty() {
            wcfg.city_name.as_str()
        } else {
            inst.city_override.as_str()
        };
        (coords, name, use_f)
    }

    pub(super) fn trigger_weather_fetch(&mut self, force: bool) {
        if self.shell_suspended {
            return;
        }
        let has_weather_consumer = self.config.widgets.items.iter().any(|w| {
            matches!(w.kind, WidgetKind::Weather | WidgetKind::Notifications)
                || (w.kind == WidgetKind::Stack && w.stack_items.contains(&WidgetKind::Weather))
        });
        if !has_weather_consumer {
            return;
        }

        let wcfg = &self.config.topbar.weather;
        let mut targets: Vec<(f64, f64, bool)> = Vec::new();
        let mut push_target = |lat: f64, lon: f64, use_f: bool| {
            if !lat.is_finite() || !lon.is_finite() {
                return;
            }
            let k = weather_key(lat, lon, use_f);
            if !targets.iter().any(|&(a, b, f)| weather_key(a, b, f) == k) {
                targets.push((lat, lon, use_f));
            }
        };

        // TopBar primary city (used by Notifications & widgets following TopBar)
        if !wcfg.city_name.trim().is_empty()
            && wcfg.latitude.is_finite()
            && wcfg.longitude.is_finite()
        {
            push_target(wcfg.latitude, wcfg.longitude, wcfg.use_fahrenheit);
        }

        for inst in &self.config.widgets.items {
            if inst.kind == WidgetKind::Weather
                || (inst.kind == WidgetKind::Stack
                    && inst.stack_items.contains(&WidgetKind::Weather))
            {
                let use_f = inst.use_fahrenheit.unwrap_or(wcfg.use_fahrenheit);
                if inst.weather_multi_city {
                    for city in &wcfg.saved_cities {
                        push_target(city.latitude, city.longitude, use_f);
                    }
                } else if let (Some((lat, lon)), _, f) = self.resolve_widget_weather_target(inst) {
                    push_target(lat, lon, f);
                }
            }
        }

        if targets.is_empty() {
            return;
        }

        // Hydrate immediately from the shared in-process weather cache when not forcing refresh
        let mut hydrated_any = false;
        let mut to_fetch: Vec<(f64, f64, bool)> = Vec::new();
        let now = Instant::now();
        for (lat, lon, use_f) in targets {
            let k = weather_key(lat, lon, use_f);
            if !force {
                if let Some(cached) = get_cached_weather(lat, lon, use_f) {
                    if !self.weather_map.contains_key(&k) {
                        hydrated_any = true;
                    }
                    self.weather_map.insert(k, cached);
                    continue;
                }
                if self.weather_retry.get(&k).is_some_and(|&(at, _)| now < at) {
                    continue;
                }
                if let Some(last) = self.last_weather_fetch.get(&k) {
                    if last.elapsed() < Duration::from_secs(20 * 60)
                        && self.weather_map.contains_key(&k)
                    {
                        continue;
                    }
                }
            }
            to_fetch.push((lat, lon, use_f));
        }

        if hydrated_any {
            self.render_all();
        }

        if to_fetch.is_empty() || self.weather_fetching {
            return;
        }

        self.weather_fetching = true;
        for &(lat, lon, use_f) in &to_fetch {
            self.last_weather_fetch
                .insert(weather_key(lat, lon, use_f), now);
        }
        let coord_raw = self.coord_hwnd.0 as isize;
        std::thread::spawn(move || {
            struct WeatherDoneGuard(isize);
            impl Drop for WeatherDoneGuard {
                fn drop(&mut self) {
                    if WIDGETS_ALIVE.load(Ordering::SeqCst) {
                        unsafe {
                            let hwnd = HWND(self.0 as *mut _);
                            if IsWindow(hwnd).as_bool() {
                                let _ = PostMessageW(
                                    hwnd,
                                    WM_APP_WIDGET_WEATHER_READY,
                                    WPARAM(0),
                                    LPARAM(0),
                                );
                            }
                        }
                    }
                }
            }
            let _done_guard = WeatherDoneGuard(coord_raw);
            let mut results = Vec::with_capacity(to_fetch.len());
            for (lat, lon, use_f) in to_fetch {
                if !WIDGETS_ALIVE.load(Ordering::SeqCst) {
                    return;
                }
                let snap = if !force {
                    get_cached_weather(lat, lon, use_f).or_else(|| {
                        fetch_weather_forecast(lat, lon, use_f).ok().inspect(|s| {
                            store_cached_weather(lat, lon, s.clone());
                        })
                    })
                } else {
                    fetch_weather_forecast(lat, lon, use_f).ok().inspect(|s| {
                        store_cached_weather(lat, lon, s.clone());
                    })
                };
                results.push((weather_key(lat, lon, use_f), snap));
            }
            if !WIDGETS_ALIVE.load(Ordering::SeqCst) {
                return;
            }
            if !results.is_empty() {
                if let Ok(mut g) = PENDING_WEATHER_BATCH.lock() {
                    g.extend(results);
                }
            }
        });
    }
}
