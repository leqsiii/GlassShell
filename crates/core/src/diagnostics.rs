//! Redacted Diagnostic Archive Exporter.

use crate::config::AppConfig;
use crate::footprint::collect_system_footprint;
use crate::logging::read_recent_logs;
use crate::meta::{APP_NAME, APP_VERSION};
use crate::paths::{self, redact_sensitive_text, ResolvedPaths};
use crate::zip_store::write_zip_archive;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// Text settings with a fixed list of values. The text of any other setting may be the user's own.
const CHOICES: &[&str] = &[
    "banner_position",
    "channel",
    "chromatic_edge",
    "corner_preset",
    "display_mode",
    "fit",
    "glass_preset",
    "language",
    "last_seen_whats_new_version",
    "log_level",
    "mode",
    "monitor_mode",
    "profile",
    "skipped_version",
    "split_center",
    "ui_density",
    "visualizer_palette",
    "win_key_target",
];

/// The settings that say something about a fault: switches, numbers and choices. A new setting with
/// free text or a list is left out by itself.
fn settings_report(cfg: &AppConfig) -> toml::Value {
    let mut cfg = cfg.clone();
    // Coordinates are numbers too.
    cfg.topbar.weather = crate::config::WeatherConfig {
        enabled: cfg.topbar.weather.enabled,
        use_fahrenheit: cfg.topbar.weather.use_fahrenheit,
        ..Default::default()
    };
    let known = toml::Value::try_from(AppConfig::default());
    match (toml::Value::try_from(&cfg), known) {
        (Ok(all), Ok(known)) => {
            only_choices("", &all, &known).unwrap_or(toml::Value::Table(Default::default()))
        }
        _ => toml::Value::Table(Default::default()),
    }
}

/// `known` are the defaults: a key that is not there is the name of an app or a screen.
fn only_choices(key: &str, value: &toml::Value, known: &toml::Value) -> Option<toml::Value> {
    use toml::Value;
    match value {
        Value::Table(table) => {
            let kept = table.iter().filter_map(|(k, v)| {
                let v = only_choices(k, v, known.get(k)?)?;
                Some((k.clone(), v))
            });
            Some(Value::Table(kept.collect()))
        }
        Value::Array(items) => Some(Value::String(format!("{} item(s)", items.len()))),
        Value::String(_) if value == known || CHOICES.contains(&key) => Some(value.clone()),
        Value::String(_) => Some(Value::String("<set>".into())),
        Value::Datetime(_) => None,
        _ => Some(value.clone()),
    }
}

/// Replaces the folders of the app with a label and every other path with `<path>`.
fn hide_paths(text: &str, p: &ResolvedPaths) -> String {
    let mut text = text.to_owned();
    // The data folder is usually inside the app folder.
    for (dir, label) in [(&p.data_dir, "<data>"), (&p.exe_dir, "<app>")] {
        let dir = dir.display().to_string();
        if !dir.is_empty() {
            text = text.replace(&dir, label);
        }
    }
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while at < text.len() {
        let rest = &bytes[at..];
        let starts_word = at == 0 || !bytes[at - 1].is_ascii_alphanumeric();
        let drive = rest.len() > 2
            && rest[0].is_ascii_alphabetic()
            && rest[1] == b':'
            && matches!(rest[2], b'\\' | b'/');
        // `\\.\DISPLAY1` is the name of a screen.
        let share = rest.len() > 2
            && rest.starts_with(br"\\")
            && (rest[2].is_ascii_alphanumeric() || rest[2] == b'?' || rest[2] >= 0x80);
        if starts_word && (drive || share) {
            let tail = &text[at + 2..];
            let end = ["\n", "\r", "\"", "'", ": ", "; ", ", ", " ("]
                .iter()
                .filter_map(|stop| tail.find(stop))
                .min()
                .unwrap_or(tail.len());
            out.push_str("<path>");
            at += 2 + end;
        } else {
            let c = text[at..].chars().next().unwrap_or_default();
            out.push(c);
            at += c.len_utf8();
        }
    }
    out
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
        crate::PerformanceProfile::current(),
        cfg.performance.hardware_acceleration,
    );

    let clean = |text: &str| redact_sensitive_text(&hide_paths(text, &p));
    let cfg_toml = clean(&toml::to_string_pretty(&settings_report(cfg)).unwrap_or_default());

    let mut manifest = collect_system_footprint(autostart_enabled, None);
    for entry in &mut manifest.entries {
        // Before TOML doubles the backslashes.
        entry.location = clean(&entry.location);
    }
    let manifest_toml =
        redact_sensitive_text(&toml::to_string_pretty(&manifest).unwrap_or_default());

    let sys_info = clean(system_specs_summary);
    let logs = clean(&without_quoted_files(&read_recent_logs(256 * 1024)));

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

/// Up to 1.1.4 an error of the TOML parser was logged with the lines of the file it is about.
fn without_quoted_files(log: &str) -> String {
    let is_entry = |line: &str| {
        line.strip_prefix('[')
            .is_some_and(|l| l.starts_with(|c: char| c.is_ascii_digit()))
    };
    // The text can begin in the middle of an entry.
    let mut quoted = true;
    let mut out = String::with_capacity(log.len());
    for line in log.lines() {
        if is_entry(line) {
            quoted = line.contains("TOML parse error");
        } else if quoted {
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_report_holds_nothing_the_user_wrote() {
        let mut cfg = AppConfig::default();
        cfg.dock.icon_size = 61.0;
        cfg.general.language = "uk".into();
        cfg.general
            .launchpad_launches
            .insert("MARK-launch".into(), 3);
        cfg.general.launchpad_pinned_apps = vec![r"D:\MARK-pin\a.exe".into()];
        cfg.control_center.custom_apps = vec![crate::config::ControlCenterAppTile {
            name: "MARK-name".into(),
            path: r"D:\MARK-path\a.exe".into(),
            args: "--token MARK-args".into(),
        }];
        cfg.wallpaper.active_wallpaper = r"D:\MARK-wall\a.png".into();
        cfg.wallpaper
            .per_monitor_wallpapers
            .insert("MARK-screen".into(), "MARK-picture".into());
        cfg.backup.custom_backup_dir = r"D:\MARK-backup".into();
        cfg.topbar.weather.city_name = "MARK-city".into();
        cfg.topbar.weather.latitude = 12.345;

        let report = toml::to_string_pretty(&settings_report(&cfg)).unwrap();
        assert!(!report.contains("MARK"), "{report}");
        assert!(!report.contains("12.345"), "{report}");
        // What helps to find a fault is still there.
        assert!(report.contains("icon_size = 61.0"), "{report}");
        assert!(report.contains("language = \"uk\""), "{report}");
    }

    #[test]
    fn old_parser_errors_leave_without_the_quoted_file() {
        let quoted = toml::from_str::<AppConfig>("[general]\nautostart = \"MARK\"\n").unwrap_err();
        let log = format!(
            "cut MARK\n[1] [ERROR] [config] invalid: {quoted}\n[2] [ERROR] [panic] a\nsecond line\n"
        );
        assert!(log.matches("MARK").count() > 1);
        let clean = without_quoted_files(&log);
        assert!(!clean.contains("MARK"), "{clean}");
        assert!(clean.contains("TOML parse error at line 2"), "{clean}");
        assert!(
            clean.ends_with("[2] [ERROR] [panic] a\nsecond line\n"),
            "{clean}"
        );
    }

    #[test]
    fn paths_outside_the_app_are_hidden() {
        let p = ResolvedPaths {
            exe_dir: r"D:\Кіт\GlassShell".into(),
            data_dir: r"D:\Кіт\GlassShell\Data".into(),
            ..paths::current_paths()
        };
        for (text, clean) in [
            (
                r"open D:\Кіт\GlassShell\Data\spaces.toml",
                r"open <data>\spaces.toml",
            ),
            (
                r"start D:\Кіт\GlassShell\glass_shell.exe",
                r"start <app>\glass_shell.exe",
            ),
            (r"C:\My Work\x.exe: denied", "<path>: denied"),
            (r"\\сервер\share\x.png (5)", "<path> (5)"),
            ("a \"E:/Secret plan/x\"\nnext", "a \"<path>\"\nnext"),
            (r"screen \\.\DISPLAY1", r"screen \\.\DISPLAY1"),
            ("https://github.com/x", "https://github.com/x"),
            (r"HKCU\Software\GlassShell", r"HKCU\Software\GlassShell"),
        ] {
            assert_eq!(hide_paths(text, &p), clean);
        }
    }
}
