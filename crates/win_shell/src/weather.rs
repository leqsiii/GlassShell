//! Privacy-first optional Weather client powered by Open-Meteo (free, zero API key, zero geolocation).
//! Makes ZERO network requests unless the user explicitly enables the Weather widget and picks a city/village.

use crate::net_guard::validate_host_public_dns;
use glass_core::json::parse_json;
use glass_core::meta::user_agent;
pub use glass_core::weather::WeatherIconKind;
use glass_core::UiLang;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetOption, WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
    WINHTTP_DISABLE_COOKIES, WINHTTP_FLAG_SECURE, WINHTTP_OPTION_DISABLE_FEATURE,
    WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_NEVER,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};

#[derive(Debug, Clone, PartialEq)]
pub struct WeatherLocation {
    pub name: String,
    pub admin1: String,
    pub country: String,
    pub latitude: f64,
    pub longitude: f64,
}

impl WeatherLocation {
    pub fn subtitle(&self) -> String {
        match (self.admin1.trim(), self.country.trim()) {
            ("", "") => String::new(),
            (a, "") => a.to_string(),
            ("", c) => c.to_string(),
            (a, c) if a.eq_ignore_ascii_case(&self.name) => c.to_string(),
            (a, c) => format!("{a}, {c}"),
        }
    }

    pub fn display_label(&self) -> String {
        let sub = self.subtitle();
        if sub.is_empty() {
            self.name.clone()
        } else {
            format!("{}, {}", self.name, sub)
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct WeatherDay {
    pub date: String,
    pub weather_code: i32,
    pub temp_max: f32,
    pub temp_min: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WeatherSnapshot {
    pub temp: f32,
    pub feels_like: f32,
    pub humidity: u8,
    pub wind_kmh: f32,
    pub weather_code: i32,
    pub is_day: bool,
    pub use_fahrenheit: bool,
    pub daily: Vec<WeatherDay>,
}

impl WeatherSnapshot {
    pub fn icon_kind(&self) -> WeatherIconKind {
        wmo_code_to_icon(self.weather_code, self.is_day)
    }

    pub fn condition_label(&self, lang: UiLang) -> &'static str {
        wmo_code_label(self.weather_code, lang)
    }
}

pub fn wmo_code_to_icon(code: i32, is_day: bool) -> WeatherIconKind {
    match code {
        0 => {
            if is_day {
                WeatherIconKind::ClearDay
            } else {
                WeatherIconKind::ClearNight
            }
        }
        1 | 2 => WeatherIconKind::PartlyCloudy,
        3 => WeatherIconKind::Cloudy,
        45 | 48 => WeatherIconKind::Fog,
        51..=67 | 80..=82 => WeatherIconKind::Rain,
        71..=77 | 85 | 86 => WeatherIconKind::Snow,
        95..=99 => WeatherIconKind::Storm,
        _ => WeatherIconKind::Cloudy,
    }
}

pub fn wmo_code_label(code: i32, lang: UiLang) -> &'static str {
    let key = match code {
        0 => "weather.cond_clear",
        1 | 2 => "weather.cond_partly_cloudy",
        3 => "weather.cond_overcast",
        45 | 48 => "weather.cond_fog",
        51..=57 => "weather.cond_drizzle",
        61..=67 | 80..=82 => "weather.cond_rain",
        71..=77 | 85 | 86 => "weather.cond_snow",
        95..=99 => "weather.cond_storm",
        _ => "weather.cond_cloudy",
    };
    lang.t(key)
}

fn url_encode_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for &b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

struct WinHttpHandleGuard(*mut std::ffi::c_void);

impl Drop for WinHttpHandleGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` is an owned WinHTTP handle returned by `WinHttpOpen*`/`WinHttpConnect`.
            let _ = unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

fn is_valid_coords(lat: f64, lon: f64) -> bool {
    lat.is_finite()
        && lon.is_finite()
        && (-90.0..=90.0).contains(&lat)
        && (-180.0..=180.0).contains(&lon)
}

/// Strictly HTTPS GET against the allowlisted hosts only: Open-Meteo and, for lyrics, lrclib.net and
/// lrcmux.dev.
pub(crate) fn winhttp_get_allowlisted(host: &str, path_and_query: &str) -> Result<String, String> {
    winhttp_get_capped(host, path_and_query, 256 * 1024)
}

/// The error of [`winhttp_get_capped`] for an answer other than 200.
pub(crate) fn http_status_error(status: u32) -> String {
    format!("Server returned HTTP {status}")
}

/// [`winhttp_get_allowlisted`] with its own limit on the size of the answer.
pub(crate) fn winhttp_get_capped(
    host: &str,
    path_and_query: &str,
    max_bytes: usize,
) -> Result<String, String> {
    if !matches!(
        host,
        "api.open-meteo.com" | "geocoding-api.open-meteo.com" | "lrclib.net" | "api.lrcmux.dev"
    ) {
        return Err("Host not allowlisted".into());
    }
    // Block DNS/hosts overrides pointing allowlisted domains at private, loopback, link-local, or CGNAT IPs.
    validate_host_public_dns(host, 443)?;
    // SAFETY: All WinHTTP handles are owned and closed on every exit path via `WinHttpHandleGuard`;
    // wide strings remain alive across the synchronous calls that read them.
    unsafe {
        let ua_w = to_wide_null(&user_agent());
        let session = WinHttpOpen(
            PCWSTR(ua_w.as_ptr()),
            WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if session.is_null() {
            return Err("WinHttpOpen failed".into());
        }
        let _session_g = WinHttpHandleGuard(session);
        let _ = WinHttpSetTimeouts(session, 5000, 5000, 5000, 6000);

        let host_w = to_wide_null(host);
        let conn = WinHttpConnect(session, PCWSTR(host_w.as_ptr()), 443, 0);
        if conn.is_null() {
            return Err("WinHttpConnect failed".into());
        }
        let _conn_g = WinHttpHandleGuard(conn);

        let path_w = to_wide_null(path_and_query);
        let req = WinHttpOpenRequest(
            conn,
            w!("GET"),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        if req.is_null() {
            return Err("WinHttpOpenRequest failed".into());
        }
        let _req_g = WinHttpHandleGuard(req);

        // Disable automatic cookies so weather requests never persist or transmit cookies.
        let disable_bytes = WINHTTP_DISABLE_COOKIES.to_ne_bytes();
        WinHttpSetOption(
            Some(req as *const std::ffi::c_void),
            WINHTTP_OPTION_DISABLE_FEATURE,
            Some(&disable_bytes),
        )
        .map_err(|_| "Failed to disable WinHTTP cookies".to_string())?;

        // Never follow redirects automatically so 3xx responses cannot bypass the host allowlist.
        let policy_bytes = WINHTTP_OPTION_REDIRECT_POLICY_NEVER.to_ne_bytes();
        WinHttpSetOption(
            Some(req as *const std::ffi::c_void),
            WINHTTP_OPTION_REDIRECT_POLICY,
            Some(&policy_bytes),
        )
        .map_err(|_| "Failed to configure WinHTTP redirect policy".to_string())?;

        WinHttpSendRequest(req, None, None, 0, 0, 0)
            .map_err(|_| "Network request failed".to_string())?;
        WinHttpReceiveResponse(req, std::ptr::null_mut())
            .map_err(|_| "No response from the server".to_string())?;

        let mut status: u32 = 0;
        let mut status_sz = std::mem::size_of::<u32>() as u32;
        WinHttpQueryHeaders(
            req,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status as *mut u32 as *mut _),
            &mut status_sz,
            std::ptr::null_mut(),
        )
        .map_err(|_| "Failed to query HTTP status".to_string())?;
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            return Err(format!("Blocked unexpected redirect HTTP {status}"));
        }
        if status != 200 {
            return Err(http_status_error(status));
        }

        let mut body: Vec<u8> = Vec::with_capacity(4096);
        let mut chunk = vec![0u8; 32 * 1024];
        loop {
            let mut avail: u32 = 0;
            WinHttpQueryDataAvailable(req, &mut avail)
                .map_err(|_| "Failed reading response size".to_string())?;
            if avail == 0 {
                break;
            }
            let to_read = (avail as usize).min(chunk.len());
            let mut read: u32 = 0;
            WinHttpReadData(req, chunk.as_mut_ptr() as *mut _, to_read as u32, &mut read)
                .map_err(|_| "Failed reading response body".to_string())?;
            if read == 0 {
                break;
            }
            let remaining = max_bytes.saturating_sub(body.len());
            if remaining == 0 {
                return Err("Response exceeded size limit".to_string());
            }
            let take = (read as usize).min(remaining);
            body.extend_from_slice(&chunk[..take]);
            if (read as usize) > remaining {
                return Err("Response exceeded size limit".to_string());
            }
        }
        String::from_utf8(body).map_err(|_| "Invalid UTF-8 payload".to_string())
    }
}

pub fn parse_geocoding_json(raw: &str) -> Result<Vec<WeatherLocation>, String> {
    let root = parse_json(raw)?;
    let Some(arr) = root.get("results").and_then(|v| v.as_array()) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for item in arr {
        let Some(name) = item.get("name").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(lat) = item.get("latitude").and_then(|v| v.as_f64()) else {
            continue;
        };
        let Some(lon) = item.get("longitude").and_then(|v| v.as_f64()) else {
            continue;
        };
        let admin1 = item
            .get("admin1")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let country = item
            .get("country")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        out.push(WeatherLocation {
            name: name.to_string(),
            admin1,
            country,
            latitude: lat,
            longitude: lon,
        });
    }
    Ok(out)
}

pub fn parse_forecast_json(raw: &str, use_fahrenheit: bool) -> Result<WeatherSnapshot, String> {
    let root = parse_json(raw)?;
    let cur = root
        .get("current")
        .ok_or_else(|| "Missing 'current' weather block".to_string())?;
    let temp = cur
        .get("temperature_2m")
        .and_then(|v| v.as_f64())
        .ok_or_else(|| "Missing temperature".to_string())? as f32;
    let feels_like = cur
        .get("apparent_temperature")
        .and_then(|v| v.as_f64())
        .unwrap_or(temp as f64) as f32;
    let humidity = cur
        .get("relative_humidity_2m")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0)
        .round()
        .clamp(0.0, 100.0) as u8;
    let wind_kmh = cur
        .get("wind_speed_10m")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0) as f32;
    let weather_code = cur
        .get("weather_code")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0)
        .round() as i32;
    let is_day = cur.get("is_day").and_then(|v| v.as_f64()).unwrap_or(1.0) >= 0.5;

    let mut daily = Vec::new();
    if let Some(d) = root.get("daily") {
        let dates = d.get("time").and_then(|v| v.as_array());
        let codes = d.get("weather_code").and_then(|v| v.as_array());
        let maxs = d.get("temperature_2m_max").and_then(|v| v.as_array());
        let mins = d.get("temperature_2m_min").and_then(|v| v.as_array());
        if let (Some(dates), Some(codes), Some(maxs), Some(mins)) = (dates, codes, maxs, mins) {
            let n = dates
                .len()
                .min(codes.len())
                .min(maxs.len())
                .min(mins.len())
                .min(5);
            for i in 0..n {
                daily.push(WeatherDay {
                    date: dates[i].as_str().unwrap_or("").to_string(),
                    weather_code: codes[i].as_f64().unwrap_or(0.0).round() as i32,
                    temp_max: maxs[i].as_f64().unwrap_or(0.0) as f32,
                    temp_min: mins[i].as_f64().unwrap_or(0.0) as f32,
                });
            }
        }
    }

    Ok(WeatherSnapshot {
        temp,
        feels_like,
        humidity,
        wind_kmh,
        weather_code,
        is_day,
        use_fahrenheit,
        daily,
    })
}

/// Searches worldwide cities, towns, and villages via Open-Meteo Geocoding API (no API key, no geolocation).
pub fn search_weather_locations(query: &str, lang: UiLang) -> Result<Vec<WeatherLocation>, String> {
    let trimmed = query.trim();
    if trimmed.chars().count() < 2 {
        return Ok(Vec::new());
    }
    let capped: String = trimmed.chars().take(128).collect();
    let lang_code = lang
        .code()
        .split('-')
        .next()
        .unwrap_or("en")
        .to_ascii_lowercase();
    let enc = url_encode_query(&capped);
    let path = format!("/v1/search?name={enc}&count=6&language={lang_code}&format=json");
    let raw = winhttp_get_allowlisted("geocoding-api.open-meteo.com", &path)?;
    parse_geocoding_json(&raw)
}

/// Resolves the localized name and administrative subtitle of a saved city for `lang` by
/// matching its coordinates within `0.1°`.
pub fn localize_city(
    name: &str,
    lat: f64,
    lon: f64,
    lang: UiLang,
) -> Result<Option<WeatherLocation>, String> {
    let results = search_weather_locations(name, lang)?;
    Ok(results
        .into_iter()
        .find(|loc| (loc.latitude - lat).abs() < 0.1 && (loc.longitude - lon).abs() < 0.1))
}

/// Fetches current weather + 5-day forecast for explicit coordinates via Open-Meteo API.
pub fn fetch_weather_forecast(
    lat: f64,
    lon: f64,
    use_fahrenheit: bool,
) -> Result<WeatherSnapshot, String> {
    if !is_valid_coords(lat, lon) {
        return Err("Invalid weather coordinates".into());
    }
    let unit = if use_fahrenheit {
        "fahrenheit"
    } else {
        "celsius"
    };
    let path = format!(
        "/v1/forecast?latitude={lat:.4}&longitude={lon:.4}&current=temperature_2m,relative_humidity_2m,apparent_temperature,is_day,weather_code,wind_speed_10m&daily=weather_code,temperature_2m_max,temperature_2m_min&temperature_unit={unit}&timezone=auto&forecast_days=5"
    );
    let raw = winhttp_get_allowlisted("api.open-meteo.com", &path)?;
    parse_forecast_json(&raw, use_fahrenheit)
}

struct WeatherCacheEntry {
    lat_key: i32,
    lon_key: i32,
    use_fahrenheit: bool,
    snap: WeatherSnapshot,
    fetched_at: Instant,
}

static WEATHER_CACHE: Mutex<Vec<WeatherCacheEntry>> = Mutex::new(Vec::new());
const WEATHER_TTL: Duration = Duration::from_secs(900);
const WEATHER_CACHE_MAX: usize = 16;

fn coord_key(v: f64) -> i32 {
    (v * 1000.0).round() as i32
}

/// Returns cached weather snapshot if matching coordinates & units and still within TTL (15 min).
pub fn get_cached_weather(lat: f64, lon: f64, use_fahrenheit: bool) -> Option<WeatherSnapshot> {
    if !is_valid_coords(lat, lon) {
        return None;
    }
    let lk = coord_key(lat);
    let ok = coord_key(lon);
    WEATHER_CACHE.lock().ok().and_then(|g| {
        g.iter()
            .find(|e| {
                e.lat_key == lk
                    && e.lon_key == ok
                    && e.use_fahrenheit == use_fahrenheit
                    && e.fetched_at.elapsed() < WEATHER_TTL
            })
            .map(|e| e.snap.clone())
    })
}

/// Stores a fresh weather snapshot into the bounded multi-city in-memory cache.
pub fn store_cached_weather(lat: f64, lon: f64, snap: WeatherSnapshot) {
    if !is_valid_coords(lat, lon) {
        return;
    }
    let lk = coord_key(lat);
    let ok = coord_key(lon);
    if let Ok(mut g) = WEATHER_CACHE.lock() {
        g.retain(|e| {
            e.fetched_at.elapsed() < WEATHER_TTL
                && !(e.lat_key == lk && e.lon_key == ok && e.use_fahrenheit == snap.use_fahrenheit)
        });
        if g.len() >= WEATHER_CACHE_MAX {
            g.remove(0);
        }
        g.push(WeatherCacheEntry {
            lat_key: lk,
            lon_key: ok,
            use_fahrenheit: snap.use_fahrenheit,
            snap,
            fetched_at: Instant::now(),
        });
    }
}

pub fn clear_weather_cache() {
    if let Ok(mut g) = WEATHER_CACHE.lock() {
        g.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_open_meteo_geocoding_and_forecast_payloads() {
        let geo = r#"{"results":[{"name":"Kyiv","latitude":50.4547,"longitude":30.5238,"country":"Ukraine","admin1":"Kyiv City"}]}"#;
        let locs = parse_geocoding_json(geo).expect("parse geo");
        assert_eq!(locs.len(), 1);
        assert_eq!(locs[0].name, "Kyiv");
        assert_eq!(locs[0].country, "Ukraine");

        let fc = r#"{
            "current":{"temperature_2m":12.4,"relative_humidity_2m":68,"apparent_temperature":10.8,"is_day":1,"weather_code":2,"wind_speed_10m":14.2},
            "daily":{"time":["2026-12-13","2026-12-14"],"weather_code":[2,61],"temperature_2m_max":[14.0,9.5],"temperature_2m_min":[5.0,3.2]}
        }"#;
        let snap = parse_forecast_json(fc, false).expect("parse forecast");
        assert!((snap.temp - 12.4).abs() < 0.01);
        assert_eq!(snap.humidity, 68);
        assert_eq!(snap.icon_kind(), WeatherIconKind::PartlyCloudy);
        assert_eq!(snap.daily.len(), 2);
        assert_eq!(snap.daily[1].weather_code, 61);
    }
}
