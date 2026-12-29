//! Native Windows HTTPS GitHub Updater (WinHTTP) + BCrypt SHA-256 & ECDSA P-256 Verification + Safe Portable Rollback.

use crate::net_guard::{is_blocked_hostname, parse_authority_host_port, validate_host_public_dns};
use crate::system_ops::{pwsh_51_exe, sys32_exe};
use glass_core::backup::create_auto_backup;
use glass_core::logging::log_msg;
use glass_core::meta::{
    user_agent, APP_EXE_NAME, APP_VERSION, PORTABLE_ARCH, RELEASE_SIGNING_PUBLIC_KEY_B64,
};
use glass_core::paths;
use glass_core::updater::{
    constant_time_hex_eq, decode_base64_strict, is_official_repo, latest_manifest_url,
    parse_github_releases_json, parse_release_manifest, parse_sha256sums, record_update_history,
    record_update_history_at, release_from_manifest, releases_api_url, select_best_release,
    validate_asset_filename, verify_manifest_for_asset, ReleaseAsset, ReleaseInfo, ReleaseManifest,
    UpdateCheckResult, UPDATE_FAILED, UPDATE_PENDING,
};
use glass_core::zip_store::{read_zip_archive, validate_zip_archive_for_extraction};
use glass_core::{AppConfig, LogLevel, UpdateChannel, UpdateConfig};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpCrackUrl, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts, URL_COMPONENTS,
    WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, WINHTTP_DISABLE_COOKIES, WINHTTP_FLAG_SECURE,
    WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_OPTION_REDIRECT_POLICY,
    WINHTTP_OPTION_REDIRECT_POLICY_NEVER, WINHTTP_QUERY_CUSTOM, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_LOCATION, WINHTTP_QUERY_STATUS_CODE,
};
use windows::Win32::Security::Cryptography::{
    BCryptCloseAlgorithmProvider, BCryptCreateHash, BCryptDestroyHash, BCryptDestroyKey,
    BCryptFinishHash, BCryptHashData, BCryptImportKeyPair, BCryptOpenAlgorithmProvider,
    BCryptVerifySignature, BCRYPT_ALG_HANDLE, BCRYPT_ECCPUBLIC_BLOB, BCRYPT_ECDSA_P256_ALGORITHM,
    BCRYPT_ECDSA_PUBLIC_P256_MAGIC, BCRYPT_FLAGS, BCRYPT_HASH_HANDLE, BCRYPT_KEY_HANDLE,
    BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS, BCRYPT_SHA256_ALGORITHM,
};
use windows::Win32::Storage::FileSystem::FILE_SHARE_READ;
use windows::Win32::System::Threading::{
    OpenProcess, WaitForSingleObject, CREATE_NO_WINDOW, PROCESS_SYNCHRONIZE,
};

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Computes raw 32-byte SHA-256 digest of an in-memory buffer via Windows BCrypt.
pub fn sha256_raw(data: &[u8]) -> Result<[u8; 32], String> {
    let mut alg = BCRYPT_ALG_HANDLE::default();
    unsafe {
        BCryptOpenAlgorithmProvider(
            &mut alg,
            BCRYPT_SHA256_ALGORITHM,
            None,
            BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS(0),
        )
        .ok()
        .map_err(|e| format!("BCryptOpenAlgorithmProvider failed: {e}"))?;
        let mut hash = BCRYPT_HASH_HANDLE::default();
        let res = (|| {
            BCryptCreateHash(alg, &mut hash, None, None, 0)
                .ok()
                .map_err(|e| format!("BCryptCreateHash failed: {e}"))?;
            if !data.is_empty() {
                BCryptHashData(hash, data, 0)
                    .ok()
                    .map_err(|e| format!("BCryptHashData failed: {e}"))?;
            }
            let mut digest = [0u8; 32];
            BCryptFinishHash(hash, &mut digest, 0)
                .ok()
                .map_err(|e| format!("BCryptFinishHash failed: {e}"))?;
            Ok(digest)
        })();
        if !hash.0.is_null() {
            let _ = BCryptDestroyHash(hash);
        }
        let _ = BCryptCloseAlgorithmProvider(alg, 0);
        res
    }
}

/// Computes lowercase hex SHA-256 digest of an in-memory buffer via Windows BCrypt.
pub fn sha256_bytes(data: &[u8]) -> Result<String, String> {
    Ok(bytes_to_hex(&sha256_raw(data)?))
}

/// Verifies an ECDSA P-256 SHA-256 signature (`r || s`, 64 bytes) against a Windows CNG
/// 72-byte `BCRYPT_ECCPUBLIC_BLOB` (`BCRYPT_ECDSA_PUBLIC_P256_MAGIC`, `cbKey = 32`, `X || Y`).
pub fn verify_ecdsa_p256_signature(
    public_key_blob: &[u8],
    payload: &[u8],
    signature: &[u8],
) -> Result<(), String> {
    if public_key_blob.len() != 72 {
        return Err(format!(
            "Invalid ECDSA P-256 public key blob length: expected 72, got {}",
            public_key_blob.len()
        ));
    }
    let magic = u32::from_le_bytes([
        public_key_blob[0],
        public_key_blob[1],
        public_key_blob[2],
        public_key_blob[3],
    ]);
    let cb_key = u32::from_le_bytes([
        public_key_blob[4],
        public_key_blob[5],
        public_key_blob[6],
        public_key_blob[7],
    ]);
    if magic != BCRYPT_ECDSA_PUBLIC_P256_MAGIC || cb_key != 32 {
        return Err("Invalid ECDSA P-256 public key header".to_string());
    }
    if signature.len() != 64 {
        return Err(format!(
            "Invalid ECDSA P-256 signature length: expected 64, got {}",
            signature.len()
        ));
    }

    let digest = sha256_raw(payload)?;
    let mut alg = BCRYPT_ALG_HANDLE::default();
    unsafe {
        BCryptOpenAlgorithmProvider(
            &mut alg,
            BCRYPT_ECDSA_P256_ALGORITHM,
            None,
            BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS(0),
        )
        .ok()
        .map_err(|e| format!("BCryptOpenAlgorithmProvider(ECDSA_P256) failed: {e}"))?;

        let mut hkey = BCRYPT_KEY_HANDLE::default();
        let res = (|| {
            BCryptImportKeyPair(
                alg,
                None,
                BCRYPT_ECCPUBLIC_BLOB,
                &mut hkey,
                public_key_blob,
                0,
            )
            .ok()
            .map_err(|e| format!("BCryptImportKeyPair failed: {e}"))?;

            BCryptVerifySignature(hkey, None, &digest, signature, BCRYPT_FLAGS(0))
                .ok()
                .map_err(|_| {
                    "Release manifest ECDSA P-256 signature verification failed".to_string()
                })
        })();

        if !hkey.0.is_null() {
            let _ = BCryptDestroyKey(hkey);
        }
        let _ = BCryptCloseAlgorithmProvider(alg, 0);
        res
    }
}

/// Verifies a Base64-encoded ECDSA P-256 signature over raw `release-manifest.toml` bytes.
pub fn verify_release_manifest_signature(
    manifest_bytes: &[u8],
    sig_b64: &str,
    pubkey_b64: &str,
) -> Result<(), String> {
    let pubkey = decode_base64_strict(pubkey_b64)
        .map_err(|e| format!("Invalid embedded signing public key: {e}"))?;
    let sig = decode_base64_strict(sig_b64)
        .map_err(|e| format!("Invalid release-manifest.sig Base64: {e}"))?;
    verify_ecdsa_p256_signature(&pubkey, manifest_bytes, &sig)
}

/// Streams a file through Windows BCrypt SHA-256 without loading the entire file into RAM.
pub fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file =
        File::open(path).map_err(|e| format!("Failed to open {}: {e}", path.display()))?;
    let mut alg = BCRYPT_ALG_HANDLE::default();
    unsafe {
        BCryptOpenAlgorithmProvider(
            &mut alg,
            BCRYPT_SHA256_ALGORITHM,
            None,
            BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS(0),
        )
        .ok()
        .map_err(|e| format!("BCryptOpenAlgorithmProvider failed: {e}"))?;
        let mut hash = BCRYPT_HASH_HANDLE::default();
        let res = (|| {
            BCryptCreateHash(alg, &mut hash, None, None, 0)
                .ok()
                .map_err(|e| format!("BCryptCreateHash failed: {e}"))?;
            let mut buf = [0u8; 64 * 1024];
            loop {
                let n = file.read(&mut buf).map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                BCryptHashData(hash, &buf[..n], 0)
                    .ok()
                    .map_err(|e| format!("BCryptHashData failed: {e}"))?;
            }
            let mut digest = [0u8; 32];
            BCryptFinishHash(hash, &mut digest, 0)
                .ok()
                .map_err(|e| format!("BCryptFinishHash failed: {e}"))?;
            Ok(bytes_to_hex(&digest))
        })();
        if !hash.0.is_null() {
            let _ = BCryptDestroyHash(hash);
        }
        let _ = BCryptCloseAlgorithmProvider(alg, 0);
        res
    }
}

fn bytes_to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

pub fn is_allowed_update_url(url: &str, cfg: &UpdateConfig) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    let Some(after) = lower.strip_prefix("https://") else {
        return false;
    };
    let authority = after.split(['/', '?', '#']).next().unwrap_or("");
    let Some((host, port_opt)) = parse_authority_host_port(authority) else {
        return false;
    };
    if is_blocked_hostname(host) {
        return false;
    }
    if let Some(port) = port_opt {
        if !cfg.custom_update_source_enabled && port != 443 {
            return false;
        }
    }
    if cfg.custom_update_source_enabled {
        return true;
    }
    matches!(
        host,
        "api.github.com"
            | "github.com"
            | "objects.githubusercontent.com"
            | "release-assets.githubusercontent.com"
    )
}

pub fn resolve_and_validate_redirect(
    current_url: &str,
    location: &str,
    cfg: &UpdateConfig,
) -> Result<String, String> {
    let loc = location.trim();
    if loc.is_empty() || loc.chars().any(|c| c.is_control()) {
        return Err("Invalid empty or malformed redirect Location header".to_string());
    }
    let candidate = if loc
        .get(..8)
        .map(|p| p.eq_ignore_ascii_case("https://"))
        .unwrap_or(false)
    {
        loc.to_string()
    } else if loc.starts_with("//") {
        format!("https:{loc}")
    } else if loc.starts_with('/') {
        let cur = current_url.trim();
        let after = cur
            .get("https://".len()..)
            .ok_or_else(|| "Current update URL is not HTTPS".to_string())?;
        let authority = after.split(['/', '?', '#']).next().unwrap_or("");
        if authority.is_empty() {
            return Err("Failed to resolve relative redirect authority".to_string());
        }
        format!("https://{authority}{loc}")
    } else {
        return Err(format!(
            "Blocked unsupported or non-HTTPS redirect target: {loc}"
        ));
    };

    if !is_allowed_update_url(&candidate, cfg) {
        return Err(format!("Blocked untrusted redirect URL: {candidate}"));
    }
    Ok(candidate)
}

struct ParsedHttpsUrl {
    host: String,
    port: u16,
    path_and_query: String,
}

fn crack_https_url(url: &str) -> Result<ParsedHttpsUrl, String> {
    let wide = to_wide_null(url);
    let mut host_buf = vec![0u16; 256];
    let mut path_buf = vec![0u16; 4096];
    let mut extra_buf = vec![0u16; 4096];

    let mut comps = URL_COMPONENTS {
        dwStructSize: std::mem::size_of::<URL_COMPONENTS>() as u32,
        lpszHostName: windows::core::PWSTR(host_buf.as_mut_ptr()),
        dwHostNameLength: host_buf.len() as u32,
        lpszUrlPath: windows::core::PWSTR(path_buf.as_mut_ptr()),
        dwUrlPathLength: path_buf.len() as u32,
        lpszExtraInfo: windows::core::PWSTR(extra_buf.as_mut_ptr()),
        dwExtraInfoLength: extra_buf.len() as u32,
        ..Default::default()
    };

    unsafe {
        WinHttpCrackUrl(&wide[..wide.len() - 1], 0, &mut comps)
            .map_err(|e| format!("Invalid URL: {e}"))?;
    }
    if comps.nScheme.0 != 2 {
        return Err("Only HTTPS URLs are permitted for update requests".to_string());
    }
    let host = String::from_utf16_lossy(&host_buf[..comps.dwHostNameLength as usize]);
    let path = String::from_utf16_lossy(&path_buf[..comps.dwUrlPathLength as usize]);
    let extra = String::from_utf16_lossy(&extra_buf[..comps.dwExtraInfoLength as usize]);
    let mut full_path = format!("{path}{extra}");
    if full_path.is_empty() {
        full_path.push('/');
    }
    let port = if comps.nPort == 0 { 443 } else { comps.nPort };
    Ok(ParsedHttpsUrl {
        host,
        port,
        path_and_query: full_path,
    })
}

struct WinHttpHandle(*mut core::ffi::c_void);
impl Drop for WinHttpHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

fn winhttp_get_bytes(
    url: &str,
    cfg: &UpdateConfig,
    extra_headers: Option<&str>,
    on_chunk: impl FnMut(&[u8], u64) -> Result<(), String>,
) -> Result<(u32, String), String> {
    winhttp_get_bytes_with_timeouts(
        url,
        cfg,
        extra_headers,
        (10_000, 10_000, 15_000, 20_000),
        on_chunk,
    )
}

fn winhttp_get_bytes_with_timeouts(
    url: &str,
    cfg: &UpdateConfig,
    extra_headers: Option<&str>,
    timeouts_ms: (i32, i32, i32, i32),
    mut on_chunk: impl FnMut(&[u8], u64) -> Result<(), String>,
) -> Result<(u32, String), String> {
    const MAX_REDIRECTS: usize = 5;
    let mut current_url = url.to_string();
    let mut active_headers = extra_headers.map(|s| s.to_string());
    let ua_w = to_wide_null(&user_agent());

    unsafe {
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
        let _sess_g = WinHttpHandle(session);
        let _ = WinHttpSetTimeouts(
            session,
            timeouts_ms.0,
            timeouts_ms.1,
            timeouts_ms.2,
            timeouts_ms.3,
        );

        for hop in 0..=MAX_REDIRECTS {
            if !is_allowed_update_url(&current_url, cfg) {
                return Err(format!("Blocked untrusted update URL: {current_url}"));
            }
            let parsed = crack_https_url(&current_url)?;
            // Re-validate host and resolved IPs on both the initial request and every redirect hop.
            validate_host_public_dns(&parsed.host, parsed.port)?;
            let host_w = to_wide_null(&parsed.host);
            let path_w = to_wide_null(&parsed.path_and_query);

            let conn = WinHttpConnect(session, PCWSTR(host_w.as_ptr()), parsed.port, 0);
            if conn.is_null() {
                return Err(format!("WinHttpConnect failed for {}", parsed.host));
            }
            let _conn_g = WinHttpHandle(conn);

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
            let _req_g = WinHttpHandle(req);

            // Disable automatic cookies so WinHTTP never sends or stores session state.
            let disable_bytes = WINHTTP_DISABLE_COOKIES.to_ne_bytes();
            WinHttpSetOption(
                Some(req as *const core::ffi::c_void),
                WINHTTP_OPTION_DISABLE_FEATURE,
                Some(&disable_bytes),
            )
            .map_err(|e| format!("Failed to disable WinHTTP cookies: {e}"))?;

            // Disable automatic redirects so every redirect hop is re-validated against the allowlist.
            let policy_bytes = WINHTTP_OPTION_REDIRECT_POLICY_NEVER.to_ne_bytes();
            WinHttpSetOption(
                Some(req as *const core::ffi::c_void),
                WINHTTP_OPTION_REDIRECT_POLICY,
                Some(&policy_bytes),
            )
            .map_err(|e| format!("Failed to configure WinHTTP redirect policy: {e}"))?;

            let headers_str = active_headers
                .as_deref()
                .unwrap_or("Accept: application/vnd.github+json\r\n");
            let headers_w = to_wide_null(headers_str);
            WinHttpSendRequest(req, Some(&headers_w[..headers_w.len() - 1]), None, 0, 0, 0)
                .map_err(|e| format!("Network request failed: {e}"))?;

            WinHttpReceiveResponse(req, std::ptr::null_mut())
                .map_err(|e| format!("Response failed: {e}"))?;

            let mut status_code = 0u32;
            let mut status_sz = std::mem::size_of::<u32>() as u32;
            WinHttpQueryHeaders(
                req,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some(&mut status_code as *mut u32 as *mut core::ffi::c_void),
                &mut status_sz,
                std::ptr::null_mut(),
            )
            .map_err(|e| format!("Query status failed: {e}"))?;

            if matches!(status_code, 301 | 302 | 303 | 307 | 308) {
                if hop >= MAX_REDIRECTS {
                    return Err("Too many HTTP redirects while downloading update".to_string());
                }
                let mut loc_buf = vec![0u16; 4096];
                let mut loc_sz = (loc_buf.len() * 2) as u32;
                WinHttpQueryHeaders(
                    req,
                    WINHTTP_QUERY_LOCATION,
                    PCWSTR::null(),
                    Some(loc_buf.as_mut_ptr() as *mut core::ffi::c_void),
                    &mut loc_sz,
                    std::ptr::null_mut(),
                )
                .map_err(|e| format!("Redirect missing Location header: {e}"))?;
                let location = String::from_utf16_lossy(&loc_buf[..(loc_sz as usize / 2)]);
                let next_url = resolve_and_validate_redirect(&current_url, &location, cfg)?;
                let next_parsed = crack_https_url(&next_url)?;
                if !next_parsed.host.eq_ignore_ascii_case(&parsed.host) {
                    active_headers = Some("Accept: application/octet-stream\r\n".to_string());
                }
                current_url = next_url;
                continue;
            }

            let mut rate_rem = String::new();
            let rem_name = to_wide_null("X-RateLimit-Remaining");
            let mut rem_buf = [0u16; 64];
            let mut rem_sz = (rem_buf.len() * 2) as u32;
            if WinHttpQueryHeaders(
                req,
                WINHTTP_QUERY_CUSTOM,
                PCWSTR(rem_name.as_ptr()),
                Some(rem_buf.as_mut_ptr() as *mut core::ffi::c_void),
                &mut rem_sz,
                std::ptr::null_mut(),
            )
            .is_ok()
            {
                rate_rem = String::from_utf16_lossy(&rem_buf[..(rem_sz as usize / 2)]);
            }

            let mut total_read = 0u64;
            loop {
                let mut avail = 0u32;
                WinHttpQueryDataAvailable(req, &mut avail)
                    .map_err(|e| format!("Read probe failed: {e}"))?;
                if avail == 0 {
                    break;
                }
                let mut buf = vec![0u8; avail as usize];
                let mut read = 0u32;
                WinHttpReadData(
                    req,
                    buf.as_mut_ptr() as *mut core::ffi::c_void,
                    avail,
                    &mut read,
                )
                .map_err(|e| format!("WinHttpReadData failed: {e}"))?;
                if read == 0 {
                    break;
                }
                total_read += read as u64;
                on_chunk(&buf[..read as usize], total_read)?;
            }

            return Ok((status_code, rate_rem));
        }

        Err("Too many HTTP redirects while downloading update".to_string())
    }
}

fn fetch_text_https_with_timeouts(
    url: &str,
    cfg: &UpdateConfig,
    timeouts_ms: (i32, i32, i32, i32),
) -> Result<String, String> {
    if !is_allowed_update_url(url, cfg) {
        return Err(format!("Blocked untrusted update URL: {url}"));
    }
    let mut body = Vec::new();
    let (status, rate_rem) = winhttp_get_bytes_with_timeouts(
        url,
        cfg,
        Some("Accept: application/vnd.github+json\r\nX-GitHub-Api-Version: 2022-11-28\r\n"),
        timeouts_ms,
        |chunk, total| {
            if total > 4 * 1024 * 1024 {
                return Err("API response exceeded 4 MiB safety limit".into());
            }
            body.extend_from_slice(chunk);
            Ok(())
        },
    )?;
    if status == 403 && rate_rem.trim() == "0" {
        return Err("GitHub API rate limit reached. Try again later.".to_string());
    }
    if status == 404 {
        return Err("GitHub repository or releases endpoint not found (404).".to_string());
    }
    if !(200..300).contains(&status) {
        return Err(format!("GitHub API returned HTTP {status}"));
    }
    String::from_utf8(body).map_err(|_| "Response was not valid UTF-8".to_string())
}

pub fn fetch_text_https(url: &str, cfg: &UpdateConfig) -> Result<String, String> {
    fetch_text_https_with_timeouts(url, cfg, (10_000, 10_000, 15_000, 20_000))
}

fn check_for_updates_with_timeouts(
    cfg: &UpdateConfig,
    timeouts_ms: (i32, i32, i32, i32),
) -> UpdateCheckResult {
    if !cfg.updates_enabled || crate::package::is_packaged() {
        return UpdateCheckResult::Disabled;
    }
    let best = |releases: &[ReleaseInfo]| {
        select_best_release(releases, APP_VERSION, cfg.channel, &cfg.skipped_version)
    };
    let from_api = || {
        let url = releases_api_url(cfg);
        match fetch_text_https_with_timeouts(&url, cfg, timeouts_ms) {
            Ok(json) => match parse_github_releases_json(&json) {
                Ok(releases) => best(&releases),
                Err(e) => {
                    UpdateCheckResult::OfflineOrError(format!("Invalid release metadata: {e}"))
                }
            },
            Err(e) => UpdateCheckResult::OfflineOrError(e),
        }
    };
    if cfg.channel != UpdateChannel::Stable {
        return from_api();
    }
    // The stable release is read from its own file, which costs no API request. The API is asked
    // only when there is something new, for the date and the notes.
    match fetch_text_https_with_timeouts(&latest_manifest_url(cfg), cfg, timeouts_ms)
        .and_then(|text| release_from_manifest(&text, cfg))
    {
        Ok(release) => match best(&[release]) {
            // Nothing to fetch the date and the notes for.
            quiet @ (UpdateCheckResult::UpToDate { .. } | UpdateCheckResult::Skipped(_)) => quiet,
            newer => glass_core::updater::newer_answer(newer, from_api()),
        },
        Err(e) => {
            log_msg(
                LogLevel::Warn,
                "updater",
                &format!("Release manifest check failed, asking the API: {e}"),
            );
            from_api()
        }
    }
}

pub fn check_for_updates_sync(cfg: &UpdateConfig) -> UpdateCheckResult {
    check_for_updates_with_timeouts(cfg, (10_000, 10_000, 15_000, 20_000))
}

/// Fast-timeout update check intended for silent background startup checks.
pub fn check_for_updates_startup_sync(cfg: &UpdateConfig) -> UpdateCheckResult {
    check_for_updates_with_timeouts(cfg, (5_000, 5_000, 8_000, 10_000))
}

pub fn download_file_https(
    url: &str,
    dest: &Path,
    cfg: &UpdateConfig,
    expected_size: Option<u64>,
    mut on_progress: impl FnMut(u64, u64),
) -> Result<(), String> {
    if !is_allowed_update_url(url, cfg) {
        return Err(format!("Blocked untrusted download URL: {url}"));
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let part = dest.with_extension("zip.part");
    let mut file = File::create(&part).map_err(|e| e.to_string())?;
    let total_expected = expected_size.unwrap_or(0);

    let res = winhttp_get_bytes(
        url,
        cfg,
        Some("Accept: application/octet-stream\r\n"),
        |chunk, total| {
            if total > 256 * 1024 * 1024 {
                return Err("Update package exceeded 256 MiB safety limit".into());
            }
            file.write_all(chunk).map_err(|e| e.to_string())?;
            on_progress(total, total_expected);
            Ok(())
        },
    );
    drop(file);

    let (status, _) = match res {
        Ok(v) => v,
        Err(e) => {
            let _ = fs::remove_file(&part);
            return Err(e);
        }
    };
    if !(200..300).contains(&status) {
        let _ = fs::remove_file(&part);
        return Err(format!("Asset download failed with HTTP {status}"));
    }
    if let Some(exp) = expected_size {
        if exp > 0 {
            let actual = fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
            if actual != exp {
                let _ = fs::remove_file(&part);
                return Err(format!(
                    "Downloaded size mismatch: expected {exp} bytes, got {actual}"
                ));
            }
        }
    }
    fs::rename(&part, dest)
        .or_else(|_| {
            let _ = fs::remove_file(dest);
            fs::rename(&part, dest)
        })
        .map_err(|e| e.to_string())
}

#[derive(Debug, Clone)]
pub struct StagedUpdate {
    pub version: String,
    pub zip_path: PathBuf,
    pub staged_dir: PathBuf,
    pub rollback_dir: PathBuf,
    pub sha256_verified: bool,
    pub manifest_signature_verified: bool,
    /// What the executable of the package must be, from the manifest that vouches for the package.
    pub exe_sha256: String,
}

/// Extracts a ZIP archive into `dest_dir` with 3-tier fallback:
/// 1) Dynamic `%SystemRoot%\System32\tar.exe` (resolved via `GetSystemDirectoryW`)
/// 2) Dynamic `WindowsPowerShell\v1.0\powershell.exe` `Expand-Archive`
/// 3) Pure-Rust `glass_core::zip_store` Store-mode reader
pub fn extract_zip_to_dir(zip_path: &Path, dest_dir: &Path) -> Result<&'static str, String> {
    // Pre-validate every archive entry path, limits, duplicates, symlinks, and offsets
    // BEFORE invoking any extractor (tar.exe, PowerShell Expand-Archive, or internal zip_store).
    validate_zip_archive_for_extraction(zip_path)?;
    fs::create_dir_all(dest_dir).map_err(|e| e.to_string())?;

    let tar_exe = sys32_exe("tar.exe");
    let tar_ok = Command::new(&tar_exe)
        .args([
            "-xf",
            &zip_path.to_string_lossy(),
            "-C",
            &dest_dir.to_string_lossy(),
        ])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(CREATE_NO_WINDOW.0)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if tar_ok
        && fs::read_dir(dest_dir)
            .map(|mut r| r.next().is_some())
            .unwrap_or(false)
    {
        return Ok("tar.exe");
    }

    let pwsh_exe = pwsh_51_exe();
    let pwsh_ok = Command::new(&pwsh_exe)
        .env("GLASS_ZIP_SRC", zip_path)
        .env("GLASS_ZIP_DST", dest_dir)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            "$ProgressPreference='SilentlyContinue'; Expand-Archive -LiteralPath $env:GLASS_ZIP_SRC -DestinationPath $env:GLASS_ZIP_DST -Force",
        ])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(CREATE_NO_WINDOW.0)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if pwsh_ok
        && fs::read_dir(dest_dir)
            .map(|mut r| r.next().is_some())
            .unwrap_or(false)
    {
        return Ok("powershell Expand-Archive");
    }

    if let Ok(entries) = read_zip_archive(zip_path) {
        for (rel, data) in entries {
            let mut out_path = dest_dir.to_path_buf();
            for comp in Path::new(&rel).components() {
                match comp {
                    Component::Normal(seg) => out_path.push(seg),
                    _ => return Err("Rejected unsafe archive extraction path".into()),
                }
            }
            if !out_path.starts_with(dest_dir) {
                return Err("Rejected unsafe archive extraction path".into());
            }
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            fs::write(&out_path, data).map_err(|e| e.to_string())?;
        }
        return Ok("internal zip_store");
    }

    Err("Failed to extract portable update archive using tar.exe, PowerShell Expand-Archive, or internal reader".to_string())
}

/// SHA-256 of the executable inside the package, as the manifest lists it.
fn manifest_exe_hash(manifest: &ReleaseManifest) -> Option<String> {
    manifest
        .assets
        .iter()
        .find(|a| {
            a.name.eq_ignore_ascii_case(APP_EXE_NAME)
                && a.architecture.eq_ignore_ascii_case(PORTABLE_ARCH)
        })
        .map(|a| a.sha256.clone())
}

/// An empty folder. What an earlier update has left there must not get into this one.
fn create_empty_dir(dir: &Path) -> Result<(), String> {
    match fs::remove_dir_all(dir) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            return Err(format!("Cannot clear {}: {e}", dir.display()));
        }
        _ => {}
    }
    if let Some(parent) = dir.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::create_dir(dir).map_err(|e| format!("Cannot create {}: {e}", dir.display()))
}

/// Runs `start` only if `exe` is the expected file. Nobody can change or replace it in between.
fn with_verified_exe<T>(
    exe: &Path,
    expected_hash: &str,
    start: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let _held = fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ.0)
        .open(exe)
        .map_err(|e| format!("Cannot open {}: {e}", exe.display()))?;
    if !constant_time_hex_eq(&sha256_file(exe)?, expected_hash) {
        return Err(format!("Staged {APP_EXE_NAME} is not the released file"));
    }
    start()
}

/// `(hash checked, signature checked, hash of the executable)`.
fn verify_staged_package_integrity(
    zip_path: &Path,
    release: &ReleaseInfo,
    asset: &ReleaseAsset,
    cfg: &UpdateConfig,
    pubkey_b64: &str,
    fetch_text: &mut impl FnMut(&str) -> Result<String, String>,
) -> Result<(bool, bool, Option<String>), String> {
    let actual_size = fs::metadata(zip_path).map(|m| m.len()).unwrap_or(0);
    let trimmed_key = pubkey_b64.trim();

    if !trimmed_key.is_empty() {
        let m_asset = release
            .manifest_asset
            .as_ref()
            .ok_or_else(|| "Release is missing signed release-manifest.toml".to_string())?;
        let s_asset = release
            .manifest_sig_asset
            .as_ref()
            .ok_or_else(|| "Release is missing release-manifest.sig signature".to_string())?;
        let manifest_txt = fetch_text(&m_asset.download_url)?;
        let sig_txt = fetch_text(&s_asset.download_url)?;
        verify_release_manifest_signature(manifest_txt.as_bytes(), &sig_txt, trimmed_key)?;
        let manifest = parse_release_manifest(&manifest_txt)?;
        let expected_hash = verify_manifest_for_asset(
            &manifest,
            &release.version,
            PORTABLE_ARCH,
            &asset.name,
            actual_size,
        )?;
        let actual_hash = sha256_file(zip_path)?;
        if !constant_time_hex_eq(&actual_hash, &expected_hash) {
            return Err("Signed manifest SHA-256 mismatch; download rejected.".to_string());
        }
        let exe_hash = manifest_exe_hash(&manifest)
            .ok_or_else(|| format!("Signed manifest does not list {APP_EXE_NAME}"))?;
        return Ok((true, true, Some(exe_hash)));
    }

    if let Some(m_asset) = &release.manifest_asset {
        let manifest_txt = fetch_text(&m_asset.download_url)?;
        let manifest = parse_release_manifest(&manifest_txt)?;
        let expected_hash = verify_manifest_for_asset(
            &manifest,
            &release.version,
            PORTABLE_ARCH,
            &asset.name,
            actual_size,
        )?;
        let actual_hash = sha256_file(zip_path)?;
        if !constant_time_hex_eq(&actual_hash, &expected_hash) {
            return Err("Manifest SHA-256 verification failed; download rejected.".to_string());
        }
        return Ok((true, false, manifest_exe_hash(&manifest)));
    }

    if let Some(sum_asset) = &release.checksums_asset {
        let sums_txt = fetch_text(&sum_asset.download_url)?;
        let expected_hash = parse_sha256sums(&sums_txt, &asset.name)
            .ok_or_else(|| format!("SHA256SUMS did not list {}", asset.name))?;
        let actual_hash = sha256_file(zip_path)?;
        if !constant_time_hex_eq(&actual_hash, &expected_hash) {
            return Err("SHA-256 checksum verification failed; download rejected.".to_string());
        }
        return Ok((true, false, parse_sha256sums(&sums_txt, APP_EXE_NAME)));
    }

    if is_official_repo(cfg) {
        return Err(
            "Official release is missing SHA256SUMS.txt / release-manifest.toml; unverified package rejected."
                .to_string(),
        );
    }

    Ok((false, false, None))
}

pub fn stage_portable_update(
    release: &ReleaseInfo,
    cfg: &AppConfig,
    mut on_progress: impl FnMut(u64, u64),
) -> Result<StagedUpdate, String> {
    if crate::package::is_packaged() {
        return Err("The Microsoft Store installs the updates of this copy".into());
    }
    let asset = release
        .portable_asset
        .as_ref()
        .ok_or_else(|| format!("Release contains no compatible {PORTABLE_ARCH} Portable ZIP"))?;
    let safe_asset_name = validate_asset_filename(&asset.name)?;

    let exe_dir = paths::current_paths().exe_dir;
    if !paths::is_dir_writable(&exe_dir) {
        return Err(format!(
            "Cannot write to {}: the update cannot be installed there",
            exe_dir.display()
        ));
    }

    let updates_root = paths::updates_dir();
    let staged_dir = updates_root.join("staging");
    let rollback_dir = updates_root.join("rollback");
    create_empty_dir(&staged_dir)?;

    let zip_path = updates_root.join(safe_asset_name);
    download_file_https(
        &asset.download_url,
        &zip_path,
        &cfg.updates,
        Some(asset.size),
        &mut on_progress,
    )?;

    let (sha256_verified, manifest_signature_verified, exe_hash) =
        match verify_staged_package_integrity(
            &zip_path,
            release,
            asset,
            &cfg.updates,
            RELEASE_SIGNING_PUBLIC_KEY_B64,
            &mut |u| fetch_text_https(u, &cfg.updates),
        ) {
            Ok(flags) => flags,
            Err(e) => {
                let _ = fs::remove_file(&zip_path);
                return Err(e);
            }
        };

    if cfg.backup.auto_backup_before_update || cfg.updates.auto_backup_before_update {
        // The user asked for this copy, so there is no update without it.
        create_auto_backup(cfg, &format!("pre-update-v{}", release.version))
            .map_err(|e| format!("Settings backup before update failed: {e}"))?;
    }

    extract_zip_to_dir(&zip_path, &staged_dir)?;

    // Support archives with either root glass_shell.exe or one top-level folder
    let extracted_root = locate_extracted_root(&staged_dir)
        .ok_or_else(|| format!("Extracted update does not contain {APP_EXE_NAME}"))?;
    let staged_exe = extracted_root.join(APP_EXE_NAME);
    let exe_sha256 = match exe_hash {
        Some(hash) => hash,
        // Only a custom source may come without a list of hashes.
        None => sha256_file(&staged_exe)?,
    };
    with_verified_exe(&staged_exe, &exe_sha256, || Ok(()))?;

    Ok(StagedUpdate {
        version: release.version.to_string(),
        zip_path,
        staged_dir: extracted_root,
        rollback_dir,
        sha256_verified,
        manifest_signature_verified,
        exe_sha256,
    })
}

fn locate_extracted_root(dir: &Path) -> Option<PathBuf> {
    if dir.join(APP_EXE_NAME).exists() {
        return Some(dir.to_path_buf());
    }
    let rd = fs::read_dir(dir).ok()?;
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() && p.join(APP_EXE_NAME).exists() {
            return Some(p);
        }
    }
    None
}

/// How long the helper waits for the running shell before it gives up on the update.
const PARENT_EXIT_TIMEOUT_MS: u32 = 12_000;
/// How much longer it then waits, only to bring the shell back once the old one is gone.
const PARENT_LATE_EXIT_TIMEOUT_MS: u32 = 120_000;

/// Starts `exe` as a fresh shell. Used by restart and by every failed-update path.
/// `storage_args` keep the data folder (`ResolvedPaths::storage_args`).
pub fn spawn_relaunch(exe: &Path, args: &[&str], storage_args: &[String]) -> Result<(), String> {
    Command::new(exe)
        .args(args)
        .args(storage_args)
        .spawn()
        .map(drop)
        .map_err(|e| format!("Failed to relaunch {}: {e}", exe.display()))
}

/// `true` once process `pid` is gone (or there is nothing to wait for).
fn wait_for_exit(pid: u32, timeout_ms: u32) -> bool {
    if pid == 0 {
        return true;
    }
    // SAFETY: Waits on a synchronize-only handle that is closed before returning.
    unsafe {
        let Ok(hproc) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else {
            return true;
        };
        let wait = WaitForSingleObject(hproc, timeout_ms);
        let _ = CloseHandle(hproc);
        wait == WAIT_OBJECT_0
    }
}

/// Runs `apply` once the old shell has exited and never leaves the user without one: any
/// failure brings the current executable back (`recover`).
fn apply_with_recovery(
    mut parent_exited: impl FnMut(u32) -> bool,
    apply: impl FnOnce() -> Result<(), String>,
    recover: impl FnOnce(),
    relaunch: bool,
) -> Result<(), String> {
    if !parent_exited(PARENT_EXIT_TIMEOUT_MS) {
        // Starting a second shell now would just hit the single-instance mutex.
        if relaunch && parent_exited(PARENT_LATE_EXIT_TIMEOUT_MS) {
            recover();
        }
        return Err("Timed out waiting for running GlassShell process to exit".into());
    }
    let result = apply();
    if result.is_err() && relaunch {
        recover();
    }
    result
}

/// Tells the helper what the executable must be. Versions before 1.2.0 do not pass it.
pub const UPDATE_HASH_ARG: &str = "--exe-sha256";
/// The version that is replaced: the helper itself is already the new one.
pub const UPDATE_FROM_ARG: &str = "--from-version";

pub fn launch_staged_updater(staged: &StagedUpdate) -> Result<(), String> {
    let current = paths::current_paths();
    let target_dir = &current.exe_dir;
    let helper_exe = staged.staged_dir.join(APP_EXE_NAME);
    let pid = std::process::id().to_string();

    with_verified_exe(&helper_exe, &staged.exe_sha256, || {
        Command::new(&helper_exe)
            .args([
                "--apply-update",
                &pid,
                &target_dir.to_string_lossy(),
                &staged.staged_dir.to_string_lossy(),
                &staged.rollback_dir.to_string_lossy(),
                &staged.version,
                UPDATE_HASH_ARG,
                &staged.exe_sha256,
                UPDATE_FROM_ARG,
                APP_VERSION,
            ])
            .args(current.storage_args())
            .creation_flags(CREATE_NO_WINDOW.0)
            .spawn()
            .map(drop)
            .map_err(|e| format!("Failed to spawn staged updater: {e}"))
    })
}

fn record_target_update_history(
    target_dir: &Path,
    from_version: &str,
    to_version: &str,
    status: &str,
    notes: &str,
) {
    // The helper runs from the staging folder, so only an explicit data folder is known to it.
    let custom = matches!(
        paths::current_paths().mode,
        paths::StorageMode::CustomDataDir { .. }
    );
    if !custom && (target_dir.join("Data").exists() || target_dir.join("portable.mode").exists()) {
        let hist_path = target_dir
            .join("Data")
            .join("Config")
            .join("update_history.toml");
        record_update_history_at(&hist_path, from_version, to_version, status, notes);
    } else {
        record_update_history(from_version, to_version, status, notes);
    }
}

/// Executed inside the staged new binary (`--apply-update <pid> <target_dir> <staged_dir> <rollback_dir> <new_ver> [--exe-sha256 <hash>] [--from-version <ver>] [storage flags]`).
/// Preserves `Data/` and `portable.mode`, keeps a rollback copy, verifies SHA-256, and leaves the
/// current executable in place on failure.
#[allow(clippy::too_many_arguments)]
pub fn apply_staged_update_cli_with_options(
    parent_pid: u32,
    target_dir: &Path,
    staged_dir: &Path,
    rollback_dir: &Path,
    from_version: Option<&str>,
    new_version: &str,
    expected_hash: Option<&str>,
    relaunch: bool,
    storage_args: &[String],
) -> Result<(), String> {
    apply_with_recovery(
        |timeout_ms| wait_for_exit(parent_pid, timeout_ms),
        || {
            apply_staged_update_core(
                target_dir,
                staged_dir,
                rollback_dir,
                from_version,
                new_version,
                expected_hash,
            )?;
            if relaunch {
                spawn_relaunch(
                    &target_dir.join(APP_EXE_NAME),
                    &["--post-update", new_version],
                    storage_args,
                )?;
            }
            Ok(())
        },
        || {
            if let Err(e) = spawn_relaunch(&target_dir.join(APP_EXE_NAME), &[], storage_args) {
                log_msg(LogLevel::Error, "updater", &e);
            }
        },
        relaunch,
    )
}

/// Puts `new_exe` in place of `current_exe` by a rename on the same volume, so a power loss leaves
/// either the old or the new file, never a partial one. On error the old file is untouched.
fn swap_executable(new_exe: &Path, current_exe: &Path, expected_hash: &str) -> Result<(), String> {
    let incoming = current_exe.with_extension("exe.new");
    let result = (|| {
        fs::copy(new_exe, &incoming)
            .map_err(|e| format!("Failed to copy new {APP_EXE_NAME}: {e}"))?;
        fs::OpenOptions::new()
            .write(true)
            .open(&incoming)
            .and_then(|f| f.sync_all())
            .map_err(|e| format!("Failed to flush new {APP_EXE_NAME}: {e}"))?;
        if !constant_time_hex_eq(&sha256_file(&incoming)?, expected_hash) {
            return Err("New executable hash verification failed".to_string());
        }
        // Retry briefly in case antivirus holds the just-exited exe for a few milliseconds
        let mut last_err = String::new();
        for _ in 0..10 {
            match fs::rename(&incoming, current_exe) {
                Ok(()) => return Ok(()),
                Err(e) => last_err = e.to_string(),
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        Err(format!("Failed to replace {APP_EXE_NAME}: {last_err}"))
    })();
    if result.is_err() {
        // Best effort: a leftover copy is overwritten by the next update.
        let _ = fs::remove_file(&incoming);
    }
    result
}

/// Copies docs and resources, folders included, without touching user data. A file that cannot be
/// copied does not undo the update: it is returned for the log and the update history.
fn copy_companion_files(staged_dir: &Path, target_dir: &Path) -> Vec<String> {
    fn copy_tree(src: &Path, dst: &Path, is_root: bool, failures: &mut Vec<String>) {
        let entries = match fs::read_dir(src) {
            Ok(rd) => rd,
            Err(e) => return failures.push(format!("{}: {e}", src.display())),
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let keep = ["Data", "Updates", "portable.mode", APP_EXE_NAME];
            if is_root && keep.iter().any(|k| name.eq_ignore_ascii_case(k)) {
                continue;
            }
            let (from, to) = (entry.path(), dst.join(&name));
            let copied = match entry.file_type() {
                Ok(t) if t.is_dir() => fs::create_dir_all(&to).map(|()| {
                    copy_tree(&from, &to, false, failures);
                }),
                Ok(t) if t.is_file() => fs::copy(&from, &to).map(drop),
                Ok(_) => Ok(()),
                Err(e) => Err(e),
            };
            if let Err(e) = copied {
                failures.push(format!("{}: {e}", to.display()));
            }
        }
    }
    let mut failures = Vec::new();
    copy_tree(staged_dir, target_dir, true, &mut failures);
    failures
}

fn apply_staged_update_core(
    target_dir: &Path,
    staged_dir: &Path,
    rollback_dir: &Path,
    from_version: Option<&str>,
    new_version: &str,
    expected_hash: Option<&str>,
) -> Result<(), String> {
    let result = replace_app_files(target_dir, staged_dir, rollback_dir, expected_hash);
    let (status, notes) = match &result {
        Ok(notes) => (UPDATE_PENDING, notes),
        Err(e) => (UPDATE_FAILED, e),
    };
    // Versions before 1.2.0 do not tell their number.
    let from = from_version.unwrap_or("?");
    record_target_update_history(target_dir, from, new_version, status, notes);
    result.map(drop)
}

/// Returns a note for the update history. After an error the old executable is still in place.
fn replace_app_files(
    target_dir: &Path,
    staged_dir: &Path,
    rollback_dir: &Path,
    expected_hash_override: Option<&str>,
) -> Result<String, String> {
    let current_exe = target_dir.join(APP_EXE_NAME);
    let new_exe = staged_dir.join(APP_EXE_NAME);
    if !new_exe.exists() {
        return Err("Staged executable missing".into());
    }
    let expected_hash = match expected_hash_override {
        Some(h) => h.to_string(),
        None => sha256_file(&new_exe)?,
    };

    let _ = fs::remove_dir_all(rollback_dir);
    fs::create_dir_all(rollback_dir).map_err(|e| e.to_string())?;

    if current_exe.exists() {
        fs::copy(&current_exe, rollback_dir.join(APP_EXE_NAME))
            .map_err(|e| format!("Failed to create rollback backup: {e}"))?;
    }

    swap_executable(&new_exe, &current_exe, &expected_hash)?;

    let failures = copy_companion_files(staged_dir, target_dir);
    Ok(if failures.is_empty() {
        "Portable self-update applied and verified".to_string()
    } else {
        let list = failures.join("; ");
        log_msg(
            LogLevel::Warn,
            "updater",
            &format!("Some update files were not copied: {list}"),
        );
        format!(
            "Update applied; {} additional file(s) were not copied",
            failures.len()
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bcrypt_sha256_matches_nist_test_vectors() {
        assert_eq!(
            sha256_bytes(b"").unwrap(),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_bytes(b"abc").unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn enforces_https_and_official_host_allowlist() {
        let cfg = UpdateConfig::default();
        assert!(is_allowed_update_url(
            "https://api.github.com/repos/leqsiii/GlassShell/releases",
            &cfg
        ));
        assert!(is_allowed_update_url(
            "https://objects.githubusercontent.com/foo/bar.zip",
            &cfg
        ));
        assert!(!is_allowed_update_url(
            "http://api.github.com/repos/leqsiii/GlassShell/releases",
            &cfg
        ));
        assert!(!is_allowed_update_url(
            "https://evil.example.com/GlassShell.zip",
            &cfg
        ));
    }

    fn sign_ecdsa_p256_for_test(payload: &[u8]) -> (Vec<u8>, Vec<u8>) {
        use windows::Win32::Security::Cryptography::{
            BCryptExportKey, BCryptFinalizeKeyPair, BCryptGenerateKeyPair, BCryptSignHash,
        };

        let digest = sha256_raw(payload).unwrap();
        let mut alg = BCRYPT_ALG_HANDLE::default();
        unsafe {
            BCryptOpenAlgorithmProvider(
                &mut alg,
                BCRYPT_ECDSA_P256_ALGORITHM,
                None,
                BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS(0),
            )
            .ok()
            .unwrap();
            let mut hkey = BCRYPT_KEY_HANDLE::default();
            BCryptGenerateKeyPair(alg, &mut hkey, 256, 0).ok().unwrap();
            BCryptFinalizeKeyPair(hkey, 0).ok().unwrap();

            let mut pub_len = 0u32;
            BCryptExportKey(hkey, None, BCRYPT_ECCPUBLIC_BLOB, None, &mut pub_len, 0)
                .ok()
                .unwrap();
            let mut pub_blob = vec![0u8; pub_len as usize];
            BCryptExportKey(
                hkey,
                None,
                BCRYPT_ECCPUBLIC_BLOB,
                Some(&mut pub_blob),
                &mut pub_len,
                0,
            )
            .ok()
            .unwrap();

            let mut sig_len = 0u32;
            BCryptSignHash(hkey, None, &digest, None, &mut sig_len, BCRYPT_FLAGS(0))
                .ok()
                .unwrap();
            let mut sig = vec![0u8; sig_len as usize];
            BCryptSignHash(
                hkey,
                None,
                &digest,
                Some(&mut sig),
                &mut sig_len,
                BCRYPT_FLAGS(0),
            )
            .ok()
            .unwrap();

            let _ = BCryptDestroyKey(hkey);
            let _ = BCryptCloseAlgorithmProvider(alg, 0);
            (pub_blob, sig)
        }
    }

    #[test]
    fn bcrypt_ecdsa_p256_sign_verify_and_reject_tampering() {
        let payload = b"schema_version = 1\nversion = \"1.0.1\"\n";
        let (pub_blob, sig) = sign_ecdsa_p256_for_test(payload);
        assert_eq!(pub_blob.len(), 72);
        assert_eq!(sig.len(), 64);

        // Valid signature succeeds
        assert!(verify_ecdsa_p256_signature(&pub_blob, payload, &sig).is_ok());

        // 1-byte tampered manifest fails
        let mut tampered_payload = payload.to_vec();
        tampered_payload[0] ^= 0x01;
        assert!(verify_ecdsa_p256_signature(&pub_blob, &tampered_payload, &sig).is_err());

        // 1-byte tampered signature fails
        let mut tampered_sig = sig.clone();
        tampered_sig[10] ^= 0x80;
        assert!(verify_ecdsa_p256_signature(&pub_blob, payload, &tampered_sig).is_err());

        // Different key fails
        let (other_pub, _) = sign_ecdsa_p256_for_test(payload);
        assert!(verify_ecdsa_p256_signature(&other_pub, payload, &sig).is_err());
    }

    #[test]
    fn a_changed_staged_file_is_never_started() {
        let root = std::env::temp_dir().join(format!("glass_upd_start_{}", std::process::id()));
        create_empty_dir(&root).unwrap();
        let exe = root.join(APP_EXE_NAME);
        fs::write(&exe, b"RELEASED").unwrap();
        let hash = sha256_bytes(b"RELEASED").unwrap();

        with_verified_exe(&exe, &hash, || {
            assert!(fs::write(&exe, b"OTHER").is_err(), "held until the start");
            assert!(fs::remove_file(&exe).is_err());
            Ok(())
        })
        .unwrap();

        fs::write(&exe, b"OTHER").unwrap();
        let started = with_verified_exe(&exe, &hash, || -> Result<(), String> {
            panic!("a foreign file was started")
        });
        assert!(started.is_err());

        // Nothing of an earlier update stays, and a folder that cannot be cleared stops this one.
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ.0)
            .open(&exe)
            .unwrap();
        assert!(create_empty_dir(&root).is_err());
        drop(held);
        create_empty_dir(&root).unwrap();
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn extract_zip_handles_spaces_and_unicode_paths() {
        let root = std::env::temp_dir().join(format!("GlassShell Тест Zip {}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let zip_path = root.join("GlassShell v1.0.1 Test.zip");
        let dest_dir = root.join("Розпаковано Тут");

        glass_core::zip_store::write_zip_archive(
            &zip_path,
            &[
                ("glass_shell.exe", b"MOCK_EXE_BYTES"),
                ("portable.mode", b"portable=1\n"),
            ],
        )
        .unwrap();

        let method = extract_zip_to_dir(&zip_path, &dest_dir).unwrap();
        assert!(!method.is_empty());
        assert_eq!(
            fs::read(dest_dir.join("glass_shell.exe")).unwrap(),
            b"MOCK_EXE_BYTES"
        );
        assert!(dest_dir.join("portable.mode").exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn apply_staged_update_v100_to_v101_preserves_data_and_records_history() {
        let root = std::env::temp_dir().join(format!("glass_upd_ok_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let target = root.join("app");
        let staged = root.join("staged");
        let rollback = root.join("rollback");
        fs::create_dir_all(target.join("Data").join("Config")).unwrap();
        fs::create_dir_all(&staged).unwrap();

        fs::write(target.join("glass_shell.exe"), b"BINARY_V100").unwrap();
        fs::write(target.join("portable.mode"), b"portable=1\nuser=custom").unwrap();
        fs::write(
            target.join("Data").join("Config").join("config.toml"),
            b"language = \"uk\"\n",
        )
        .unwrap();

        fs::write(staged.join("glass_shell.exe"), b"BINARY_V101_NEW").unwrap();
        fs::write(staged.join("README.md"), b"New README 1.0.1").unwrap();
        for (dir, name, body) in [
            (&staged, "new.jpg", "new"),
            (&staged, "both.jpg", "updated"),
            (&target, "both.jpg", "old"),
            (&target, "mine.jpg", "user"),
        ] {
            fs::create_dir_all(dir.join("Wallpapers")).unwrap();
            fs::write(dir.join("Wallpapers").join(name), body).unwrap();
        }
        // Even if staged has default Data/ or portable.mode, target's must NOT be overwritten
        fs::write(staged.join("portable.mode"), b"OVERWRITE_ATTEMPT").unwrap();

        apply_staged_update_core(&target, &staged, &rollback, Some("1.0.0"), "1.0.1", None)
            .unwrap();

        assert_eq!(
            fs::read(target.join("glass_shell.exe")).unwrap(),
            b"BINARY_V101_NEW"
        );
        assert_eq!(
            fs::read_to_string(target.join("portable.mode")).unwrap(),
            "portable=1\nuser=custom"
        );
        assert_eq!(
            fs::read_to_string(target.join("Data").join("Config").join("config.toml")).unwrap(),
            "language = \"uk\"\n"
        );
        assert_eq!(
            fs::read_to_string(target.join("README.md")).unwrap(),
            "New README 1.0.1"
        );
        for (name, body) in [
            ("new.jpg", "new"),
            ("both.jpg", "updated"),
            ("mine.jpg", "user"),
        ] {
            let got = fs::read_to_string(target.join("Wallpapers").join(name)).unwrap();
            assert_eq!(got, body);
        }
        assert!(!target.join("glass_shell.exe.new").exists());
        assert_eq!(
            fs::read(rollback.join("glass_shell.exe")).unwrap(),
            b"BINARY_V100"
        );
        let hist = fs::read_to_string(
            target
                .join("Data")
                .join("Config")
                .join("update_history.toml"),
        )
        .unwrap();
        assert!(hist.contains("status = \"Pending\""), "{hist}");
        assert!(hist.contains("from_version = \"1.0.0\""), "{hist}");
        assert!(hist.contains("to_version = \"1.0.1\""), "{hist}");

        let _ = fs::remove_dir_all(&root);
    }

    /// Runs the recovery wrapper with scripted parent waits; returns `(applied, recovered, ok)`.
    fn recovery_run(waits: &[bool], apply_ok: bool, relaunch: bool) -> (bool, bool, bool) {
        let mut waits = waits.iter().copied();
        let (mut applied, mut recovered) = (false, false);
        let result = apply_with_recovery(
            |_| waits.next().expect("unexpected wait"),
            || {
                applied = true;
                apply_ok.then_some(()).ok_or_else(|| "boom".to_string())
            },
            || recovered = true,
            relaunch,
        );
        (applied, recovered, result.is_ok())
    }

    #[test]
    fn failed_update_always_brings_the_shell_back() {
        assert_eq!(recovery_run(&[true], true, true), (true, false, true));
        assert_eq!(recovery_run(&[true], false, true), (true, true, false));
        // Old shell exits late: no update, but the current executable is started again.
        assert_eq!(
            recovery_run(&[false, true], true, true),
            (false, true, false)
        );
        // Old shell never exits: it is still there, so nothing is started.
        assert_eq!(
            recovery_run(&[false, false], true, true),
            (false, false, false)
        );
        assert_eq!(recovery_run(&[true], false, false), (true, false, false));
        assert_eq!(recovery_run(&[false], true, false), (false, false, false));
    }

    #[test]
    fn a_failed_swap_leaves_the_old_version_and_says_so() {
        let root = std::env::temp_dir().join(format!("glass_upd_rb_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let target = root.join("app");
        let staged = root.join("staged");
        let rollback = root.join("rollback");
        fs::create_dir_all(target.join("Data").join("Config")).unwrap();
        fs::create_dir_all(&staged).unwrap();

        fs::write(target.join("glass_shell.exe"), b"ORIGINAL_V100_GOOD").unwrap();
        fs::write(
            target.join("Data").join("Config").join("config.toml"),
            b"keep = true\n",
        )
        .unwrap();
        fs::write(staged.join("glass_shell.exe"), b"CORRUPTED_V101").unwrap();

        let err = apply_staged_update_core(
            &target,
            &staged,
            &rollback,
            None,
            "1.0.1",
            Some("0000000000000000000000000000000000000000000000000000000000000000"),
        )
        .unwrap_err();
        assert!(err.contains("hash verification failed"));

        // The original binary and the user data were not touched, and the history says so.
        assert_eq!(
            fs::read(target.join("glass_shell.exe")).unwrap(),
            b"ORIGINAL_V100_GOOD"
        );
        assert_eq!(
            fs::read_to_string(target.join("Data").join("Config").join("config.toml")).unwrap(),
            "keep = true\n"
        );
        let hist = fs::read_to_string(
            target
                .join("Data")
                .join("Config")
                .join("update_history.toml"),
        )
        .unwrap();
        assert!(hist.contains("status = \"Failed\""), "{hist}");

        let _ = fs::remove_dir_all(&root);
    }

    fn encode_base64_for_test(input: &[u8]) -> String {
        const TABLE: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
        for chunk in input.chunks(3) {
            let b0 = chunk[0] as u32;
            let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
            let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
            let n = (b0 << 16) | (b1 << 8) | b2;
            out.push(TABLE[((n >> 18) & 63) as usize] as char);
            out.push(TABLE[((n >> 12) & 63) as usize] as char);
            if chunk.len() > 1 {
                out.push(TABLE[((n >> 6) & 63) as usize] as char);
            } else {
                out.push('=');
            }
            if chunk.len() > 2 {
                out.push(TABLE[(n & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
        out
    }

    #[test]
    fn redirect_validator_blocks_untrusted_hosts_downgrades_and_protocol_relative_urls() {
        let cfg = UpdateConfig::default();
        assert!(!is_allowed_update_url(
            "https://github.com@evil.example.com/a.zip",
            &cfg
        ));
        assert!(!is_allowed_update_url(
            "https://github.com:8443/a.zip",
            &cfg
        ));

        assert_eq!(
            resolve_and_validate_redirect(
                "https://github.com/leqsiii/GlassShell/releases/download/v1.0.1/a.zip",
                "https://objects.githubusercontent.com/github-production-release-asset/a.zip",
                &cfg
            )
            .unwrap(),
            "https://objects.githubusercontent.com/github-production-release-asset/a.zip"
        );
        assert_eq!(
            resolve_and_validate_redirect(
                "https://github.com/leqsiii/GlassShell/releases/download/v1.0.1/a.zip",
                "/leqsiii/GlassShell/releases/download/v1.0.1/b.zip",
                &cfg
            )
            .unwrap(),
            "https://github.com/leqsiii/GlassShell/releases/download/v1.0.1/b.zip"
        );

        assert!(resolve_and_validate_redirect(
            "https://github.com/a.zip",
            "https://evil.example.com/a.zip",
            &cfg
        )
        .is_err());
        assert!(resolve_and_validate_redirect(
            "https://github.com/a.zip",
            "http://objects.githubusercontent.com/a.zip",
            &cfg
        )
        .is_err());
        assert!(resolve_and_validate_redirect(
            "https://github.com/a.zip",
            "//evil.example.com/a.zip",
            &cfg
        )
        .is_err());

        // Even with a custom update source enabled, loopback/private/link-local/CGNAT hosts remain blocked.
        let custom_cfg = UpdateConfig {
            custom_update_source_enabled: true,
            ..Default::default()
        };
        for blocked_url in [
            "https://localhost/a.zip",
            "https://127.0.0.1/a.zip",
            "https://10.0.0.5/a.zip",
            "https://100.64.0.1/a.zip",
            "https://169.254.169.254/latest/meta-data/",
            "https://172.16.0.1/a.zip",
            "https://192.168.1.1/a.zip",
            "https://[::1]/a.zip",
            "https://[fc00::1]:8443/a.zip",
            "https://[::ffff:127.0.0.1]/a.zip",
            "https://0x7f000001/a.zip",
        ] {
            assert!(
                !is_allowed_update_url(blocked_url, &custom_cfg),
                "expected blocked SSRF URL: {blocked_url}"
            );
            assert!(
                resolve_and_validate_redirect("https://github.com/a.zip", blocked_url, &custom_cfg)
                    .is_err(),
                "expected blocked SSRF redirect: {blocked_url}"
            );
        }
        assert!(is_allowed_update_url(
            "https://updates.example.com/releases.json",
            &custom_cfg
        ));
    }

    #[test]
    fn extract_zip_rejects_zip_slip_before_extraction() {
        let root = std::env::temp_dir().join(format!("glass_zipslip_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let dest = root.join("dest");
        fs::create_dir_all(&dest).unwrap();
        let zip_path = root.join("malicious.zip");
        let escaped = root.join("zip_slip_escape.txt");

        // Build a raw Store ZIP with "../zip_slip_escape.txt"
        let name = b"../zip_slip_escape.txt";
        let data = b"PWNED";
        let crc = glass_core::zip_store::crc32(data);
        let size = data.len() as u32;
        let mut raw = Vec::new();
        raw.extend_from_slice(&0x0403_4B50u32.to_le_bytes());
        raw.extend_from_slice(&20u16.to_le_bytes());
        raw.extend_from_slice(&0x0800u16.to_le_bytes());
        raw.extend_from_slice(&0u16.to_le_bytes());
        raw.extend_from_slice(&0u16.to_le_bytes());
        raw.extend_from_slice(&0u16.to_le_bytes());
        raw.extend_from_slice(&crc.to_le_bytes());
        raw.extend_from_slice(&size.to_le_bytes());
        raw.extend_from_slice(&size.to_le_bytes());
        raw.extend_from_slice(&(name.len() as u16).to_le_bytes());
        raw.extend_from_slice(&0u16.to_le_bytes());
        raw.extend_from_slice(name);
        raw.extend_from_slice(data);
        let cd_offset = raw.len() as u32;
        let mut cd = Vec::new();
        cd.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&0x0800u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&crc.to_le_bytes());
        cd.extend_from_slice(&size.to_le_bytes());
        cd.extend_from_slice(&size.to_le_bytes());
        cd.extend_from_slice(&(name.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(name);
        let cd_size = cd.len() as u32;
        raw.extend_from_slice(&cd);
        raw.extend_from_slice(&0x0605_4B50u32.to_le_bytes());
        raw.extend_from_slice(&0u16.to_le_bytes());
        raw.extend_from_slice(&0u16.to_le_bytes());
        raw.extend_from_slice(&1u16.to_le_bytes());
        raw.extend_from_slice(&1u16.to_le_bytes());
        raw.extend_from_slice(&cd_size.to_le_bytes());
        raw.extend_from_slice(&cd_offset.to_le_bytes());
        raw.extend_from_slice(&0u16.to_le_bytes());
        fs::write(&zip_path, &raw).unwrap();

        assert!(extract_zip_to_dir(&zip_path, &dest).is_err());
        assert!(
            !escaped.exists(),
            "Zip Slip file must never be created outside dest_dir"
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn strict_ecdsa_verification_enforces_signature_without_bypass() {
        let root = std::env::temp_dir().join(format!("glass_ecdsa_strict_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();

        let zip_name = format!("GlassShell-v1.0.1-{PORTABLE_ARCH}-Portable.zip");
        let zip_path = root.join(&zip_name);
        let zip_bytes = b"SIGNED_PACKAGE_BYTES";
        fs::write(&zip_path, zip_bytes).unwrap();
        let zip_sha = sha256_bytes(zip_bytes).unwrap();
        let exe_sha = sha256_bytes(b"EXE").unwrap();

        let manifest_txt = format!(
            "schema_version = 1\napp_name = \"GlassShell\"\nversion = \"1.0.1\"\ntag = \"v1.0.1\"\nprerelease = false\n\n[[assets]]\nname = \"{zip_name}\"\narchitecture = \"{PORTABLE_ARCH}\"\nsize = {}\nsha256 = \"{zip_sha}\"\n\n[[assets]]\nname = \"glass_shell.exe\"\narchitecture = \"{PORTABLE_ARCH}\"\nsize = 3\nsha256 = \"{exe_sha}\"\n",
            zip_bytes.len()
        );
        let (pub_blob, sig_bytes) = sign_ecdsa_p256_for_test(manifest_txt.as_bytes());
        let pub_b64 = encode_base64_for_test(&pub_blob);
        let sig_b64 = encode_base64_for_test(&sig_bytes);

        let asset = ReleaseAsset {
            name: zip_name.clone(),
            size: zip_bytes.len() as u64,
            download_url: "https://github.com/leqsiii/GlassShell/releases/download/v1.0.1/pkg.zip"
                .to_string(),
        };
        let manifest_asset = ReleaseAsset {
            name: "release-manifest.toml".to_string(),
            size: manifest_txt.len() as u64,
            download_url: "https://github.com/leqsiii/GlassShell/releases/download/v1.0.1/release-manifest.toml"
                .to_string(),
        };
        let sig_asset = ReleaseAsset {
            name: "release-manifest.sig".to_string(),
            size: sig_b64.len() as u64,
            download_url: "https://github.com/leqsiii/GlassShell/releases/download/v1.0.1/release-manifest.sig"
                .to_string(),
        };
        let sums_asset = ReleaseAsset {
            name: "SHA256SUMS.txt".to_string(),
            size: 128,
            download_url:
                "https://github.com/leqsiii/GlassShell/releases/download/v1.0.1/SHA256SUMS.txt"
                    .to_string(),
        };

        let cfg = UpdateConfig {
            custom_update_source_enabled: true,
            ..Default::default()
        };

        // 1) Missing signature must fail even when checksums & custom source are enabled
        let release_no_sig = ReleaseInfo {
            tag_name: "v1.0.1".to_string(),
            version: glass_core::semver::SemVer::parse("1.0.1").unwrap(),
            title: "v1.0.1".to_string(),
            published_at: String::new(),
            notes: String::new(),
            html_url: String::new(),
            prerelease: false,
            draft: false,
            portable_asset: Some(asset.clone()),
            checksums_asset: Some(sums_asset.clone()),
            manifest_asset: Some(manifest_asset.clone()),
            manifest_sig_asset: None,
        };
        assert!(verify_staged_package_integrity(
            &zip_path,
            &release_no_sig,
            &asset,
            &cfg,
            &pub_b64,
            &mut |_| Ok(manifest_txt.clone()),
        )
        .is_err());

        // 2) Tampered signature must fail
        let release_full = ReleaseInfo {
            manifest_sig_asset: Some(sig_asset.clone()),
            ..release_no_sig
        };
        let mut bad_sig = sig_bytes.clone();
        bad_sig[0] ^= 0xFF;
        let bad_sig_b64 = encode_base64_for_test(&bad_sig);
        assert!(verify_staged_package_integrity(
            &zip_path,
            &release_full,
            &asset,
            &cfg,
            &pub_b64,
            &mut |u| {
                if u.ends_with(".sig") {
                    Ok(bad_sig_b64.clone())
                } else {
                    Ok(manifest_txt.clone())
                }
            },
        )
        .is_err());

        // 3) Valid signature + matching SHA-256 succeeds
        let res = verify_staged_package_integrity(
            &zip_path,
            &release_full,
            &asset,
            &cfg,
            &pub_b64,
            &mut |u| {
                if u.ends_with(".sig") {
                    Ok(sig_b64.clone())
                } else {
                    Ok(manifest_txt.clone())
                }
            },
        )
        .unwrap();
        assert_eq!(res, (true, true, Some(exe_sha)));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn embedded_release_signing_public_key_imports_into_windows_cng() {
        let key_b64 = RELEASE_SIGNING_PUBLIC_KEY_B64.trim();
        assert!(
            !key_b64.is_empty(),
            "RELEASE_SIGNING_PUBLIC_KEY_B64 must be configured"
        );
        let blob = decode_base64_strict(key_b64).expect("valid Base64 public key");
        // Verify CNG imports the key and rejects an invalid zeroed signature cleanly
        // (error must be signature mismatch, NOT key import or header failure).
        let err = verify_ecdsa_p256_signature(&blob, b"test-manifest", &[0u8; 64])
            .expect_err("zero signature must be rejected");
        assert!(
            err.contains("verification failed"),
            "expected CNG signature verification error after successful key import, got: {err}"
        );
    }
}
