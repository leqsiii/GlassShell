//! Redacted Diagnostic Archive Exporter.

use crate::config::AppConfig;
use crate::footprint::collect_system_footprint;
use crate::logging::read_recent_logs;
use crate::meta::{APP_NAME, APP_VERSION};
use crate::paths::{self, redact_sensitive_text};
use crate::zip_store::write_zip_archive;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// What the user wrote or where they are says nothing about a fault.
fn strip_personal_content(cfg: &mut AppConfig) {
    cfg.topbar.weather = crate::config::WeatherConfig {
        enabled: cfg.topbar.weather.enabled,
        use_fahrenheit: cfg.topbar.weather.use_fahrenheit,
        ..Default::default()
    };
    for widget in &mut cfg.widgets.items {
        widget.note_title.clear();
        widget.note_text.clear();
        widget.note_others.clear();
        widget.city_override.clear();
        widget.weather_lat_override = None;
        widget.weather_lon_override = None;
        widget.pinned_title_hint.clear();
    }
}

pub fn export_diagnostics_zip(
    cfg: &AppConfig,
    system_specs_summary: &str,
    autostart_enabled: bool,
    dest: &Path,
) -> Result<(), String> {
    let p = paths::current_paths();
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let summary = format!(
        "{APP_NAME} Diagnostics Report\nVersion: {APP_VERSION}\nStorage Mode: {}\nPortable Marker Present: {}\nPortable Dir Read-Only: {}\nTimestamp (Unix): {ts}\nTelemetry Enabled: {}\nPerformance Profile: {:?}\nHardware Acceleration: {}\n",
        p.mode_label(),
        p.marker_present,
        p.portable_dir_readonly,
        cfg.privacy.telemetry_enabled,
        cfg.performance.profile,
        cfg.performance.hardware_acceleration,
    );

    let exe_dir = p.exe_dir.clone();
    let mut sanitized_cfg = cfg.normalize_paths_for_export(Some(&exe_dir));
    strip_personal_content(&mut sanitized_cfg);
    let mut cfg_toml = toml::to_string_pretty(&sanitized_cfg).unwrap_or_default();
    cfg_toml = redact_sensitive_text(&cfg_toml);

    let manifest = collect_system_footprint(autostart_enabled, None);
    let manifest_toml =
        redact_sensitive_text(&toml::to_string_pretty(&manifest).unwrap_or_default());

    let sys_info = redact_sensitive_text(system_specs_summary);
    let logs = read_recent_logs(256 * 1024);

    write_zip_archive(
        dest,
        &[
            ("summary.txt", summary.as_bytes()),
            ("system_info.txt", sys_info.as_bytes()),
            ("sanitized_config.toml", cfg_toml.as_bytes()),
            ("manifest.toml", manifest_toml.as_bytes()),
            ("recent_logs.log", logs.as_bytes()),
        ],
    )
}
