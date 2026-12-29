//! Centralized product and repository metadata.
//!
//! All runtime version displays, updater queries, package names, and user-agent strings
//! read from this single module, which derives `APP_VERSION` directly from `Cargo.toml`.

pub const APP_NAME: &str = "GlassShell";
pub const APP_EXE_NAME: &str = "glass_shell.exe";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

pub const DEFAULT_REPO_OWNER: &str = "leqsiii";
pub const DEFAULT_REPO_NAME: &str = "GlassShell";
pub const GITHUB_REPO_URL: &str = "https://github.com/leqsiii/GlassShell";
pub const GITHUB_RELEASES_URL: &str = "https://github.com/leqsiii/GlassShell/releases";
pub const GITHUB_ISSUES_URL: &str = "https://github.com/leqsiii/GlassShell/issues";
pub const GITHUB_DISCUSSIONS_URL: &str = "https://github.com/leqsiii/GlassShell/discussions";
pub const GITHUB_FEATURE_REQUEST_URL: &str =
    "https://github.com/leqsiii/GlassShell/issues/new?template=feature_request.yml";
/// The author's monobank jar. A donation gives nothing in return, which the Store requires for an
/// outside payment.
pub const DONATE_URL: &str = "https://send.monobank.ua/jar/3DTgzTonB5";
pub const GITHUB_CHANGELOG_URL: &str =
    "https://github.com/leqsiii/GlassShell/blob/main/CHANGELOG.md";

pub const PORTABLE_MARKER_FILE: &str = "portable.mode";
/// The architecture of this build, as release files and the manifest name it.
pub const PORTABLE_ARCH: &str = if cfg!(target_arch = "aarch64") {
    "Windows-ARM64"
} else {
    "Windows-x64"
};

/// Base64-encoded 72-byte Windows CNG `BCRYPT_ECCPUBLIC_BLOB` (ECDSA P-256) for verifying
/// signed `release-manifest.toml` + `release-manifest.sig` files from official GitHub Releases.
/// Paired private key is stored strictly outside git in GitHub Actions Secret
/// `RELEASE_SIGNING_PRIVATE_KEY` (or `RELEASE_SIGNING_PRIVATE_KEY_B64`).
pub const RELEASE_SIGNING_PUBLIC_KEY_B64: &str =
    "RUNTMSAAAAB9Mq5NbPiREhb303AlBYg2lUzzAB7rOZMA/CASsBESh14BlflT6rxtZCLCGwSENJzV2IRVk37qstb+HVLruuZV";

pub fn has_release_signing_public_key() -> bool {
    !RELEASE_SIGNING_PUBLIC_KEY_B64.trim().is_empty()
}

pub fn user_agent() -> String {
    format!("{APP_NAME}/{APP_VERSION}")
}

/// Percent-encodes a query parameter value per RFC 3986 (unreserved characters kept literal).
pub fn url_encode_query_value(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 16);
    for b in value.as_bytes() {
        match *b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char);
            }
            other => {
                use std::fmt::Write;
                let _ = write!(&mut out, "%{other:02X}");
            }
        }
    }
    out
}

/// Builds a prefilled GitHub Bug Report Issue URL using `.github/ISSUE_TEMPLATE/bug_report.yml`.
pub fn build_bug_report_url(os_summary: &str, storage_mode: &str) -> String {
    let version_val = if storage_mode.trim().is_empty() {
        APP_VERSION.to_string()
    } else {
        format!("{APP_VERSION} ({})", storage_mode.trim())
    };
    let mut url = format!(
        "{GITHUB_ISSUES_URL}/new?template=bug_report.yml&version={}",
        url_encode_query_value(&version_val)
    );
    let os_clean = os_summary.trim();
    if !os_clean.is_empty() {
        url.push_str("&os=");
        url.push_str(&url_encode_query_value(os_clean));
    }
    url
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::updater::decode_base64_strict;

    #[test]
    fn embedded_ecdsa_public_key_is_valid_cng_p256_blob() {
        assert!(has_release_signing_public_key());
        let blob = decode_base64_strict(RELEASE_SIGNING_PUBLIC_KEY_B64)
            .expect("embedded public key must be valid Base64");
        assert_eq!(
            blob.len(),
            72,
            "CNG BCRYPT_ECCPUBLIC_BLOB for P-256 is 72 bytes"
        );
        assert_eq!(
            &blob[0..4],
            b"ECS1",
            "magic must be BCRYPT_ECDSA_PUBLIC_P256_MAGIC"
        );
        let cb_key = u32::from_le_bytes([blob[4], blob[5], blob[6], blob[7]]);
        assert_eq!(cb_key, 32, "P-256 key coordinate size must be 32 bytes");
    }

    #[test]
    fn bug_report_url_encodes_version_and_os_safely() {
        let url = build_bug_report_url("Windows 11 24H2 (Build 26100) & DPI 150%", "Portable");
        assert!(url.starts_with(
            "https://github.com/leqsiii/GlassShell/issues/new?template=bug_report.yml&version="
        ));
        assert!(url.contains(&format!("{APP_VERSION}%20%28Portable%29")));
        assert!(url.contains("&os=Windows%2011%2024H2%20%28Build%2026100%29%20%26%20DPI%20150%25"));
    }
}
