//! Pure-core GitHub Release discovery, asset selection, SHA-256 verification, and update history.

use crate::config::{UpdateChannel, UpdateConfig};
use crate::json::parse_json;
use crate::meta::{APP_NAME, APP_VERSION, DEFAULT_REPO_NAME, DEFAULT_REPO_OWNER, PORTABLE_ARCH};
use crate::paths;
use crate::semver::SemVer;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Component, Path};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseAsset {
    pub name: String,
    pub size: u64,
    pub download_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub tag_name: String,
    pub version: SemVer,
    pub title: String,
    pub published_at: String,
    pub notes: String,
    pub html_url: String,
    pub prerelease: bool,
    pub draft: bool,
    pub portable_asset: Option<ReleaseAsset>,
    pub checksums_asset: Option<ReleaseAsset>,
    pub manifest_asset: Option<ReleaseAsset>,
    pub manifest_sig_asset: Option<ReleaseAsset>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseManifestAsset {
    pub name: String,
    pub architecture: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseManifest {
    pub schema_version: u32,
    pub app_name: String,
    pub version: String,
    pub tag: String,
    pub prerelease: bool,
    #[serde(default)]
    pub assets: Vec<ReleaseManifestAsset>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCheckResult {
    UpToDate {
        current: String,
        latest: Option<String>,
    },
    UpdateAvailable(ReleaseInfo),
    Skipped(ReleaseInfo),
    Disabled,
    OfflineOrError(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateHistoryEntry {
    pub timestamp_unix: u64,
    pub from_version: String,
    pub to_version: String,
    pub status: String,
    pub notes: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdateHistoryStore {
    #[serde(default)]
    pub entries: Vec<UpdateHistoryEntry>,
}

pub fn is_official_repo(cfg: &UpdateConfig) -> bool {
    cfg.repo_owner.eq_ignore_ascii_case(DEFAULT_REPO_OWNER)
        && cfg.repo_name.eq_ignore_ascii_case(DEFAULT_REPO_NAME)
}

pub fn releases_api_url(cfg: &UpdateConfig) -> String {
    format!(
        "https://api.github.com/repos/{}/{}/releases?per_page=15",
        cfg.repo_owner.trim(),
        cfg.repo_name.trim()
    )
}

/// The manifest of the newest stable release. A file of the release, not the API, so it has no
/// hourly request limit. GitHub leaves drafts and prereleases out of `latest`.
pub fn latest_manifest_url(cfg: &UpdateConfig) -> String {
    format!(
        "https://github.com/{}/{}/releases/latest/download/release-manifest.toml",
        cfg.repo_owner.trim(),
        cfg.repo_name.trim()
    )
}

/// What the manifest alone tells about a release: no date and no notes. Nothing here is trusted
/// for an install: the download still checks the signature and the hash.
pub fn release_from_manifest(toml_str: &str, cfg: &UpdateConfig) -> Result<ReleaseInfo, String> {
    let manifest = parse_release_manifest(toml_str)?;
    if manifest.schema_version != 1 || manifest.app_name != APP_NAME {
        return Err("Release manifest is of another schema or app".to_string());
    }
    let version = SemVer::parse(&manifest.version)
        .ok_or_else(|| format!("Invalid version in manifest: {}", manifest.version))?;
    // The tag becomes a part of the download URLs.
    let tag = manifest.tag;
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+');
    if !tag.chars().all(plain) || SemVer::parse(&tag).as_ref() != Some(&version) {
        return Err(format!("Release manifest tag mismatch: {tag}"));
    }
    let repo = format!(
        "https://github.com/{}/{}/releases",
        cfg.repo_owner.trim(),
        cfg.repo_name.trim()
    );
    let file = |name: &str, size: u64| ReleaseAsset {
        name: name.to_string(),
        size,
        download_url: format!("{repo}/download/{tag}/{name}"),
    };
    let assets: Vec<ReleaseAsset> = manifest
        .assets
        .iter()
        .filter(|a| is_safe_asset_filename(&a.name))
        .map(|a| file(&a.name, a.size))
        .collect();
    let portable_asset = select_portable_asset(&assets, PORTABLE_ARCH);
    // Without one the release would read as "up to date": let the API answer instead.
    if portable_asset.is_none() {
        return Err("Release manifest lists no portable package".to_string());
    }
    Ok(ReleaseInfo {
        title: format!("GlassShell {tag}"),
        published_at: String::new(),
        notes: String::new(),
        html_url: format!("{repo}/tag/{tag}"),
        prerelease: manifest.prerelease || version.is_prerelease(),
        draft: false,
        portable_asset,
        checksums_asset: None,
        manifest_asset: Some(file("release-manifest.toml", 0)),
        manifest_sig_asset: Some(file("release-manifest.sig", 0)),
        version,
        tag_name: tag,
    })
}

pub fn validate_asset_filename(name: &str) -> Result<&str, String> {
    if name.is_empty()
        || name.len() > 255
        || name.trim() != name
        || name == "."
        || name == ".."
        || name.ends_with('.')
        || name.ends_with(' ')
        || name.contains('\0')
        || name.chars().any(|c| {
            c.is_control() || matches!(c, '/' | '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*')
        })
        || crate::zip_store::is_windows_reserved_device_name(name)
    {
        return Err(format!("Unsafe remote asset filename rejected: {name}"));
    }
    let mut comps = Path::new(name).components();
    match (comps.next(), comps.next()) {
        (Some(Component::Normal(_)), None) => Ok(name),
        _ => Err(format!("Unsafe remote asset filename rejected: {name}")),
    }
}

pub fn is_safe_asset_filename(name: &str) -> bool {
    validate_asset_filename(name).is_ok()
}

pub fn parse_github_releases_json(json_str: &str) -> Result<Vec<ReleaseInfo>, String> {
    let val = parse_json(json_str)?;
    let arr = val
        .as_array()
        .ok_or_else(|| "Expected JSON array from GitHub Releases API".to_string())?;

    let mut out = Vec::new();
    for item in arr {
        let draft = item.get("draft").and_then(|v| v.as_bool()).unwrap_or(false);
        if draft {
            continue;
        }
        let Some(tag_name) = item.get("tag_name").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(version) = SemVer::parse(tag_name) else {
            continue;
        };
        let prerelease_flag = item
            .get("prerelease")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let prerelease = prerelease_flag || version.is_prerelease();
        let title = item
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or(tag_name)
            .to_string();
        let published_at = item
            .get("published_at")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let notes = item
            .get("body")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let html_url = item
            .get("html_url")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

        let mut assets = Vec::new();
        if let Some(raw_assets) = item.get("assets").and_then(|v| v.as_array()) {
            for a in raw_assets {
                let Some(name) = a.get("name").and_then(|v| v.as_str()) else {
                    continue;
                };
                if !is_safe_asset_filename(name) {
                    continue;
                }
                let Some(url) = a.get("browser_download_url").and_then(|v| v.as_str()) else {
                    continue;
                };
                let size = a.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
                assets.push(ReleaseAsset {
                    name: name.to_string(),
                    size,
                    download_url: url.to_string(),
                });
            }
        }

        let portable_asset = select_portable_asset(&assets, PORTABLE_ARCH);
        let checksums_asset = assets
            .iter()
            .find(|a| {
                let nl = a.name.to_ascii_lowercase();
                nl == "sha256sums.txt" || nl.ends_with(".sha256") || nl.contains("checksum")
            })
            .cloned();
        let manifest_asset = assets
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case("release-manifest.toml"))
            .cloned();
        let manifest_sig_asset = assets
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case("release-manifest.sig"))
            .cloned();

        out.push(ReleaseInfo {
            tag_name: tag_name.to_string(),
            version,
            title,
            published_at,
            notes,
            html_url,
            prerelease,
            draft,
            portable_asset,
            checksums_asset,
            manifest_asset,
            manifest_sig_asset,
        });
    }
    Ok(out)
}

fn select_portable_asset(assets: &[ReleaseAsset], arch: &str) -> Option<ReleaseAsset> {
    let arch_l = arch.to_ascii_lowercase();
    assets
        .iter()
        .find(|a| {
            let nl = a.name.to_ascii_lowercase();
            nl.ends_with(".zip") && nl.contains("portable") && nl.contains(&arch_l)
        })
        .or_else(|| {
            assets.iter().find(|a| {
                let nl = a.name.to_ascii_lowercase();
                nl.ends_with(".zip") && nl.contains(&arch_l)
            })
        })
        .or_else(|| {
            assets.iter().find(|a| {
                let nl = a.name.to_ascii_lowercase();
                // Only a package that names no architecture: another one would not start here.
                nl.ends_with(".zip")
                    && nl.contains("portable")
                    && !nl.contains("x64")
                    && !nl.contains("arm64")
            })
        })
        .cloned()
}

/// Formats the `Updates & About` top banner text for [`UpdateCheckResult::UpToDate`].
///
/// Avoids confusing strings like `You are up to date (v1.1.0 • v1.0.2)` by showing only
/// `(v{current})` when equal/no latest exists, and `newer_template` (`{cur}`, `{latest}`)
/// when the installed build is strictly newer than the latest published release.
pub fn format_up_to_date_status(
    up_to_date_label: &str,
    newer_template: &str,
    current: &str,
    latest: Option<&str>,
) -> String {
    let cur_clean = current.trim().trim_start_matches('v');
    if let Some(raw_latest) = latest {
        let lat_clean = raw_latest.trim().trim_start_matches('v');
        if let (Some(cur_v), Some(lat_v)) = (SemVer::parse(cur_clean), SemVer::parse(lat_clean)) {
            if cur_v > lat_v {
                return newer_template
                    .replace("{cur}", cur_clean)
                    .replace("{latest}", lat_clean);
            }
        }
    }
    format!("{up_to_date_label} (v{cur_clean})")
}

/// Returns `Some(release)` only when an automatic startup check finds a newer non-skipped
/// release that has not already been dismissed during the current session.
/// Up-to-date, skipped, disabled, and offline/error results stay completely silent.
pub fn should_prompt_startup_update<'a>(
    result: &'a UpdateCheckResult,
    dismissed_version: Option<&str>,
) -> Option<&'a ReleaseInfo> {
    match result {
        UpdateCheckResult::UpdateAvailable(rel) => {
            let rel_ver = rel.version.to_string();
            let dismissed = dismissed_version
                .map(|v| v.trim().trim_start_matches('v'))
                .filter(|v| !v.is_empty());
            if dismissed == Some(rel_ver.as_str()) {
                None
            } else {
                Some(rel)
            }
        }
        UpdateCheckResult::UpToDate { .. }
        | UpdateCheckResult::Skipped(_)
        | UpdateCheckResult::Disabled
        | UpdateCheckResult::OfflineOrError(_) => None,
    }
}

/// The answer of the API for a release the manifest has announced. The list can lag behind the
/// file, so an older one or none at all does not take the new version back.
pub fn newer_answer(announced: UpdateCheckResult, api: UpdateCheckResult) -> UpdateCheckResult {
    let version = |r: &UpdateCheckResult| match r {
        UpdateCheckResult::UpdateAvailable(rel) | UpdateCheckResult::Skipped(rel) => {
            Some(rel.version.clone())
        }
        _ => None,
    };
    if version(&api) >= version(&announced) {
        api
    } else {
        announced
    }
}

pub fn select_best_release(
    releases: &[ReleaseInfo],
    current_version_str: &str,
    channel: UpdateChannel,
    skipped_version: &str,
) -> UpdateCheckResult {
    let Some(current) = SemVer::parse(current_version_str) else {
        return UpdateCheckResult::OfflineOrError("Invalid local version".into());
    };

    let best = releases
        .iter()
        .filter(|r| !r.draft)
        .filter(|r| match channel {
            UpdateChannel::Stable => !r.prerelease,
            UpdateChannel::Beta => true,
        })
        .filter(|r| r.portable_asset.is_some())
        .max_by(|a, b| a.version.cmp(&b.version));

    let Some(best) = best else {
        return UpdateCheckResult::UpToDate {
            current: current.to_string(),
            latest: None,
        };
    };

    if best.version <= current {
        return UpdateCheckResult::UpToDate {
            current: current.to_string(),
            latest: Some(best.version.to_string()),
        };
    }

    let best_ver_str = best.version.to_string();
    if !skipped_version.trim().is_empty()
        && skipped_version.trim().trim_start_matches('v') == best_ver_str
    {
        return UpdateCheckResult::Skipped(best.clone());
    }

    UpdateCheckResult::UpdateAvailable(best.clone())
}

pub fn parse_sha256sums(contents: &str, asset_name: &str) -> Option<String> {
    let target = asset_name.trim().to_ascii_lowercase();
    for line in contents.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        if hash.len() != 64 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
            continue;
        }
        let rest = parts
            .next()
            .unwrap_or("")
            .trim_start_matches('*')
            .trim_start_matches("./");
        let file_only = rest
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(rest)
            .to_ascii_lowercase();
        if file_only == target {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

pub fn constant_time_hex_eq(a: &str, b: &str) -> bool {
    let ab = a.trim().to_ascii_lowercase().into_bytes();
    let bb = b.trim().to_ascii_lowercase().into_bytes();
    if ab.len() != bb.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in ab.iter().zip(bb.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn parse_release_manifest(toml_str: &str) -> Result<ReleaseManifest, String> {
    toml::from_str::<ReleaseManifest>(toml_str)
        .map_err(|e| format!("Invalid release-manifest.toml: {e}"))
}

pub fn verify_manifest_for_asset(
    manifest: &ReleaseManifest,
    expected_version: &SemVer,
    expected_arch: &str,
    asset_name: &str,
    actual_size: u64,
) -> Result<String, String> {
    if manifest.schema_version != 1 {
        return Err(format!(
            "Unsupported release manifest schema_version {}",
            manifest.schema_version
        ));
    }
    if manifest.app_name != APP_NAME {
        return Err(format!(
            "Release manifest app_name mismatch: {}",
            manifest.app_name
        ));
    }
    let manifest_ver = SemVer::parse(&manifest.version)
        .ok_or_else(|| format!("Invalid version in manifest: {}", manifest.version))?;
    if &manifest_ver != expected_version {
        return Err(format!(
            "Release manifest version mismatch: expected {}, got {}",
            expected_version, manifest_ver
        ));
    }
    let entry = manifest
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case(asset_name))
        .ok_or_else(|| format!("Release manifest does not list asset {asset_name}"))?;
    if !entry.architecture.eq_ignore_ascii_case(expected_arch) {
        return Err(format!(
            "Release manifest architecture mismatch for {asset_name}: {}",
            entry.architecture
        ));
    }
    if actual_size == 0 || entry.size != actual_size {
        return Err(format!(
            "Release manifest size mismatch for {asset_name}: expected {}, got {actual_size}",
            entry.size
        ));
    }
    if entry.sha256.len() != 64 || !entry.sha256.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!(
            "Invalid SHA-256 digest in manifest for {asset_name}"
        ));
    }
    Ok(entry.sha256.to_ascii_lowercase())
}

pub fn decode_base64_strict(input: &str) -> Result<Vec<u8>, String> {
    let cleaned: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if cleaned.is_empty() || !cleaned.len().is_multiple_of(4) {
        return Err("Invalid Base64 length".to_string());
    }
    let decode_char = |c: u8| -> Result<Option<u8>, String> {
        match c {
            b'A'..=b'Z' => Ok(Some(c - b'A')),
            b'a'..=b'z' => Ok(Some(c - b'a' + 26)),
            b'0'..=b'9' => Ok(Some(c - b'0' + 52)),
            b'+' => Ok(Some(62)),
            b'/' => Ok(Some(63)),
            b'=' => Ok(None),
            _ => Err(format!("Invalid Base64 character: 0x{c:02X}")),
        }
    };

    let mut out = Vec::with_capacity((cleaned.len() / 4) * 3);
    let (chunks, _) = cleaned.as_chunks::<4>();
    let total_chunks = chunks.len();
    for (idx, ch) in chunks.iter().enumerate() {
        let a = decode_char(ch[0])?.ok_or("Unexpected '=' padding in Base64")?;
        let b = decode_char(ch[1])?.ok_or("Unexpected '=' padding in Base64")?;
        let c = decode_char(ch[2])?;
        let d = decode_char(ch[3])?;
        let is_last = idx + 1 == total_chunks;
        if (!is_last && (c.is_none() || d.is_none())) || (c.is_none() && d.is_some()) {
            return Err("Malformed Base64 padding".to_string());
        }
        out.push((a << 2) | (b >> 4));
        if let Some(cv) = c {
            out.push((b << 4) | (cv >> 2));
            if let Some(dv) = d {
                out.push((cv << 6) | dv);
            }
        }
    }
    Ok(out)
}

pub fn load_update_history_from(path: &Path) -> Vec<UpdateHistoryEntry> {
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    toml::from_str::<UpdateHistoryStore>(&raw)
        .map(|s| s.entries)
        .unwrap_or_default()
}

pub fn load_update_history() -> Vec<UpdateHistoryEntry> {
    let p = paths::current_paths().update_history_path();
    load_update_history_from(&p)
}

pub fn record_update_history_at(
    path: &Path,
    from_version: &str,
    to_version: &str,
    status: &str,
    notes: &str,
) {
    let mut entries = load_update_history_from(path);
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    entries.insert(
        0,
        UpdateHistoryEntry {
            timestamp_unix: ts,
            from_version: from_version.to_string(),
            to_version: to_version.to_string(),
            status: status.to_string(),
            notes: notes.to_string(),
        },
    );
    entries.truncate(25);
    save_update_history(path, entries);
}

fn save_update_history(path: &Path, entries: Vec<UpdateHistoryEntry>) {
    let saved = toml::to_string_pretty(&UpdateHistoryStore { entries })
        .map_err(|e| e.to_string())
        .and_then(|text| {
            crate::atomic_file::replace_file(path, text.as_bytes()).map_err(|e| e.to_string())
        });
    if let Err(e) = saved {
        crate::logging::log_msg(
            crate::config::LogLevel::Warn,
            "updater",
            &format!("Update history was not saved: {e}"),
        );
    }
}

/// The new files are in place, but the new version has not started yet.
pub const UPDATE_PENDING: &str = "Pending";
pub const UPDATE_INSTALLED: &str = "Installed";
/// The old version stayed as it was.
pub const UPDATE_FAILED: &str = "Failed";

/// Called once the shell is up: the update to this version is installed only now.
pub fn confirm_installed_update() {
    confirm_installed_update_at(&paths::current_paths().update_history_path(), APP_VERSION);
}

fn confirm_installed_update_at(path: &Path, version: &str) {
    let mut entries = load_update_history_from(path);
    let Some(last) = entries.first_mut() else {
        return;
    };
    if last.status == UPDATE_PENDING && last.to_version == version {
        last.status = UPDATE_INSTALLED.into();
        save_update_history(path, entries);
    }
}

pub fn record_update_history(from_version: &str, to_version: &str, status: &str, notes: &str) {
    let p = paths::current_paths().update_history_path();
    record_update_history_at(&p, from_version, to_version, status, notes);
}

pub fn current_app_version() -> &'static str {
    APP_VERSION
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_update_is_installed_only_after_its_version_has_started() {
        let path = std::env::temp_dir().join(format!("glass_confirm_{}.toml", std::process::id()));
        let _ = fs::remove_file(&path);
        let status = || load_update_history_from(&path)[0].status.clone();
        confirm_installed_update_at(&path, "2.0.0");
        assert!(!path.exists());

        record_update_history_at(&path, "1.0.0", "2.0.0", UPDATE_PENDING, "");
        confirm_installed_update_at(&path, "1.0.0");
        assert_eq!(status(), UPDATE_PENDING, "the old version runs");
        confirm_installed_update_at(&path, "2.0.0");
        assert_eq!(status(), UPDATE_INSTALLED);

        record_update_history_at(&path, "2.0.0", "3.0.0", UPDATE_FAILED, "");
        confirm_installed_update_at(&path, "3.0.0");
        assert_eq!(status(), UPDATE_FAILED);
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_manifest_alone_offers_an_update_with_urls_pinned_to_its_tag() {
        let text = r#"
            schema_version = 1
            app_name = "GlassShell"
            version = "9.0.0"
            tag = "v9.0.0"
            prerelease = false
            [[assets]]
            name = "GlassShell-v9.0.0-Windows-x64-Portable.zip"
            architecture = "Windows-x64"
            size = 10
            sha256 = "00"
        "#
        .replace("Windows-x64", PORTABLE_ARCH);
        let cfg = UpdateConfig::default();
        let release = release_from_manifest(&text, &cfg).unwrap();
        let pinned = "https://github.com/leqsiii/GlassShell/releases/download/v9.0.0/";
        let zip = release.portable_asset.as_ref().unwrap();
        assert!(zip.download_url.starts_with(pinned));
        assert!(release
            .manifest_sig_asset
            .as_ref()
            .unwrap()
            .download_url
            .starts_with(pinned));
        assert!(matches!(
            select_best_release(&[release], "1.0.0", UpdateChannel::Stable, ""),
            UpdateCheckResult::UpdateAvailable(_)
        ));
        let elsewhere = text.replace("tag = \"v9.0.0\"", "tag = \"v9.0.0/../x\"");
        assert!(release_from_manifest(&elsewhere, &cfg).is_err());
    }

    #[test]
    fn each_architecture_gets_only_its_own_package() {
        let assets = |names: &[&str]| -> Vec<ReleaseAsset> {
            names
                .iter()
                .map(|name| ReleaseAsset {
                    name: name.to_string(),
                    size: 1,
                    download_url: String::new(),
                })
                .collect()
        };
        let x64 = "GlassShell-v1.2.0-Windows-x64-Portable.zip";
        let arm = "GlassShell-v1.2.0-Windows-ARM64-Portable.zip";
        let picked = |names: &[&str], arch: &str| {
            select_portable_asset(&assets(names), arch).map(|a| a.name)
        };
        for names in [[x64, arm], [arm, x64]] {
            assert_eq!(picked(&names, "Windows-x64").as_deref(), Some(x64));
            assert_eq!(picked(&names, "Windows-ARM64").as_deref(), Some(arm));
        }
        assert_eq!(picked(&[x64], "Windows-ARM64"), None);
        assert_eq!(picked(&[arm], "Windows-x64"), None);
        assert!(picked(&["MyShell-Portable.zip"], "Windows-ARM64").is_some());
    }

    #[test]
    fn stable_channel_ignores_prereleases_and_selects_portable_zip() {
        let json = r#"[
          {
            "tag_name": "v1.2.0-beta.1",
            "prerelease": true,
            "draft": false,
            "body": "Beta",
            "assets": [
              {"name": "GlassShell-v1.2.0-beta.1-Windows-x64-Portable.zip", "size": 100, "browser_download_url": "https://github.com/leqsiii/GlassShell/releases/download/v1.2.0-beta.1/a.zip"}
            ]
          },
          {
            "tag_name": "v1.1.0",
            "prerelease": false,
            "draft": false,
            "body": "Stable",
            "assets": [
              {"name": "GlassShell-v1.1.0-Windows-x64-Portable.zip", "size": 200, "browser_download_url": "https://github.com/leqsiii/GlassShell/releases/download/v1.1.0/b.zip"},
              {"name": "SHA256SUMS.txt", "size": 90, "browser_download_url": "https://github.com/leqsiii/GlassShell/releases/download/v1.1.0/SHA256SUMS.txt"}
            ]
          }
        ]"#
        .replace("Windows-x64", PORTABLE_ARCH);
        let parsed = parse_github_releases_json(&json).unwrap();
        match select_best_release(&parsed, "1.0.0", UpdateChannel::Stable, "") {
            UpdateCheckResult::UpdateAvailable(r) => {
                assert_eq!(r.version.to_string(), "1.1.0");
                assert!(r.portable_asset.is_some());
                assert!(r.checksums_asset.is_some());
            }
            other => panic!("Unexpected result: {other:?}"),
        }
        match select_best_release(&parsed, "1.0.0", UpdateChannel::Beta, "") {
            UpdateCheckResult::UpdateAvailable(r) => {
                assert_eq!(r.version.to_string(), "1.2.0-beta.1");
            }
            other => panic!("Unexpected beta result: {other:?}"),
        }
        match select_best_release(&parsed, "1.0.0", UpdateChannel::Stable, "v1.1.0") {
            UpdateCheckResult::Skipped(r) => assert_eq!(r.version.to_string(), "1.1.0"),
            other => panic!("Expected skipped, got {other:?}"),
        }

        // The list of the API may lag behind the manifest.
        let of = |current: &str, releases: &[ReleaseInfo]| {
            select_best_release(releases, current, UpdateChannel::Stable, "")
        };
        let announced = || of("1.0.0", &parsed);
        let mut older = parsed.clone();
        older
            .iter_mut()
            .for_each(|r| r.version = SemVer::parse("1.0.5").unwrap());
        older.iter_mut().for_each(|r| r.prerelease = false);
        for late in [of("1.0.0", &older), of("1.0.0", &[]), of("9.0.0", &parsed)] {
            match newer_answer(announced(), late) {
                UpdateCheckResult::UpdateAvailable(r) => {
                    assert_eq!(r.version.to_string(), "1.1.0");
                }
                other => panic!("the new version was taken back: {other:?}"),
            }
        }
        // The same or a newer one brings the notes and the date.
        let mut full = parsed.clone();
        full.iter_mut().for_each(|r| r.notes = "Notes".into());
        match newer_answer(announced(), of("1.0.0", &full)) {
            UpdateCheckResult::UpdateAvailable(r) => assert_eq!(r.notes, "Notes"),
            other => panic!("Unexpected result: {other:?}"),
        }
    }

    #[test]
    fn parses_sha256sums_correctly() {
        let txt = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  GlassShell-v1.1.0-Windows-x64-Portable.zip\n";
        let found = parse_sha256sums(txt, "GlassShell-v1.1.0-Windows-x64-Portable.zip").unwrap();
        assert!(constant_time_hex_eq(
            &found,
            "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
        ));
    }

    #[test]
    fn parses_and_validates_release_manifest_asset() {
        let toml_txt = r#"
schema_version = 1
app_name = "GlassShell"
version = "1.0.1"
tag = "v1.0.1"
prerelease = false

[[assets]]
name = "GlassShell-v1.0.1-Windows-x64-Portable.zip"
architecture = "Windows-x64"
size = 1400000
sha256 = "0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF"
"#;
        let m = parse_release_manifest(toml_txt).unwrap();
        let ver = SemVer::parse("1.0.1").unwrap();
        let hash = verify_manifest_for_asset(
            &m,
            &ver,
            "Windows-x64",
            "GlassShell-v1.0.1-Windows-x64-Portable.zip",
            1400000,
        )
        .unwrap();
        assert_eq!(
            hash,
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
        );

        // Reject wrong version, wrong size, wrong arch
        assert!(verify_manifest_for_asset(
            &m,
            &SemVer::parse("1.0.2").unwrap(),
            "Windows-x64",
            "GlassShell-v1.0.1-Windows-x64-Portable.zip",
            1400000
        )
        .is_err());
        assert!(verify_manifest_for_asset(
            &m,
            &ver,
            "Windows-x64",
            "GlassShell-v1.0.1-Windows-x64-Portable.zip",
            999
        )
        .is_err());
        assert!(verify_manifest_for_asset(
            &m,
            &ver,
            "Windows-ARM64",
            "GlassShell-v1.0.1-Windows-x64-Portable.zip",
            1400000
        )
        .is_err());
    }

    #[test]
    fn base64_decode_handles_valid_and_rejects_invalid() {
        assert_eq!(decode_base64_strict("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(decode_base64_strict(" YWJj\r\n ").unwrap(), b"abc");
        assert!(decode_base64_strict("").is_err());
        assert!(decode_base64_strict("!!!").is_err());
        assert!(decode_base64_strict("aG=s").is_err());
    }

    #[test]
    fn asset_filename_validator_rejects_traversal_slashes_nul_and_reserved_names() {
        assert!(validate_asset_filename("GlassShell-v1.0.1-Windows-x64-Portable.zip").is_ok());
        assert!(validate_asset_filename("SHA256SUMS.txt").is_ok());

        for bad in [
            "",
            ".",
            "..",
            "../evil.zip",
            "sub/evil.zip",
            r"sub\evil.zip",
            "C:evil.zip",
            "evil.zip:stream",
            "evil\0.zip",
            "CON.zip",
            "NUL",
            "aux.txt",
            "LPT1.zip",
            "trailing.",
            " leading.zip",
        ] {
            assert!(
                validate_asset_filename(bad).is_err(),
                "expected '{bad}' to be rejected"
            );
        }

        let json = r#"[
          {
            "tag_name": "v1.1.0",
            "prerelease": false,
            "draft": false,
            "assets": [
              {"name": "../evil-Windows-x64-Portable.zip", "size": 100, "browser_download_url": "https://github.com/leqsiii/GlassShell/releases/download/v1.1.0/evil.zip"},
              {"name": "CON.zip", "size": 100, "browser_download_url": "https://github.com/leqsiii/GlassShell/releases/download/v1.1.0/con.zip"}
            ]
          }
        ]"#;
        let parsed = parse_github_releases_json(json).unwrap();
        assert_eq!(parsed.len(), 1);
        assert!(parsed[0].portable_asset.is_none());
    }

    #[test]
    fn up_to_date_banner_handles_equal_none_and_newer_installed_versions() {
        let tpl = "Newer than latest release (installed v{cur} • latest v{latest})";
        assert_eq!(
            format_up_to_date_status("You are up to date", tpl, "1.1.0", None),
            "You are up to date (v1.1.0)"
        );
        assert_eq!(
            format_up_to_date_status("You are up to date", tpl, "1.1.0", Some("1.1.0")),
            "You are up to date (v1.1.0)"
        );
        assert_eq!(
            format_up_to_date_status("You are up to date", tpl, "1.1.0", Some("1.0.2")),
            "Newer than latest release (installed v1.1.0 • latest v1.0.2)"
        );
        assert_eq!(
            format_up_to_date_status("You are up to date", tpl, "v1.1.0", Some("v1.0.9")),
            "Newer than latest release (installed v1.1.0 • latest v1.0.9)"
        );
    }

    #[test]
    fn startup_update_prompt_is_silent_unless_new_and_undismissed() {
        let json = r#"[
          {
            "tag_name": "v1.1.0",
            "prerelease": false,
            "draft": false,
            "assets": [
              {"name": "GlassShell-v1.1.0-Windows-x64-Portable.zip", "size": 100, "browser_download_url": "https://github.com/leqsiii/GlassShell/releases/download/v1.1.0/a.zip"}
            ]
          }
        ]"#;
        let rel = parse_github_releases_json(json).unwrap().remove(0);
        let avail = UpdateCheckResult::UpdateAvailable(rel.clone());

        assert!(should_prompt_startup_update(&avail, None).is_some());
        assert!(should_prompt_startup_update(&avail, Some("1.0.9")).is_some());
        assert!(should_prompt_startup_update(&avail, Some("1.1.0")).is_none());
        assert!(should_prompt_startup_update(&avail, Some("v1.1.0")).is_none());

        assert!(should_prompt_startup_update(
            &UpdateCheckResult::UpToDate {
                current: "1.1.0".into(),
                latest: Some("1.1.0".into()),
            },
            None
        )
        .is_none());
        assert!(should_prompt_startup_update(&UpdateCheckResult::Skipped(rel), None).is_none());
        assert!(should_prompt_startup_update(&UpdateCheckResult::Disabled, None).is_none());
        assert!(should_prompt_startup_update(
            &UpdateCheckResult::OfflineOrError("offline".into()),
            None
        )
        .is_none());
    }
}
