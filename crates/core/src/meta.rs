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

pub const PORTABLE_MARKER_FILE: &str = "portable.mode";
pub const PORTABLE_ARCH: &str = "Windows-x64";

/// Base64-encoded 72-byte Windows CNG `BCRYPT_ECCPUBLIC_BLOB` (ECDSA P-256) for verifying
/// signed `release-manifest.toml` + `release-manifest.sig` files from official GitHub Releases.
/// Empty until the repository owner runs `scripts/sign-manifest.ps1 -GenerateKeyPair`,
/// embeds the public key here, and stores the private key in GitHub Actions Secret
/// `RELEASE_SIGNING_PRIVATE_KEY_B64`.
pub const RELEASE_SIGNING_PUBLIC_KEY_B64: &str = "";

pub fn user_agent() -> String {
    format!("{APP_NAME}/{APP_VERSION}")
}
