# GlassShell Update System

## Architecture

- **Metadata & Selection (`glass_core::updater`, `semver`)**:
  - `Stable` first reads `https://github.com/<owner>/<repo>/releases/latest/download/release-manifest.toml`: a file, so it has no hourly request limit.
  - Asks `https://api.github.com/repos/<owner>/<repo>/releases?per_page=15` (default `leqsiii/GlassShell`) when that manifest names a newer version or cannot be read, and always for the `Beta` channel.
  - Filters out `draft` releases; `Stable` channel strictly excludes `prerelease` tags and SemVer prerelease suffixes (`-beta`, `-rc`).
  - Compares versions using full SemVer precedence (`MAJOR.MINOR.PATCH[-prerelease]`).
- **Transport, Signed Manifest & Verification (`glass_win_shell::updater_win`)**:
  - Uses Windows native `WinHTTP` with `WINHTTP_FLAG_SECURE` (HTTPS-only).
  - Restricts official downloads to `api.github.com`, `github.com`, `objects.githubusercontent.com`, and `release-assets.githubusercontent.com`.
  - Streams into a `.zip.part` file and verifies exact asset byte size.
  - **Signed Release Manifest (Windows CNG ECDSA P-256 + SHA-256)**:
    - Releases publish `release-manifest.toml` alongside `release-manifest.sig` (signed in CI using `RELEASE_SIGNING_PRIVATE_KEY_B64` via `scripts/sign-manifest.ps1`).
    - When `RELEASE_SIGNING_PUBLIC_KEY_B64` is embedded in `crates/core/src/meta.rs`, the updater verifies the ECDSA P-256 signature via `BCryptVerifySignature` **before** trusting manifest contents, validates version/architecture/size, and verifies the downloaded ZIP's SHA-256.
    - While `RELEASE_SIGNING_PUBLIC_KEY_B64` is empty (pending initial keypair setup), official releases still require and verify SHA-256 against `release-manifest.toml` or `SHA256SUMS.txt` and reject unverified packages.
- **Extraction Fallback**:
  - Dynamically resolves Windows system binaries via `GetSystemDirectoryW` / `GetWindowsDirectoryW` (never hardcodes `C:\Windows\System32`).
  - 3-tier extraction: `tar.exe` -> PowerShell `Expand-Archive` -> internal pure-Rust `zip_store` reader.
- **Portable Self-Update & Rollback**:
  1. Creates an automatic ZIP backup in `Data/Backups/` if enabled. Without it the update stops.
  2. Empties `Updates/staging/`, extracts the verified package there and checks `glass_shell.exe` against the hash in the manifest. A folder that cannot be emptied stops the update.
  3. Spawns the staged `glass_shell.exe --apply-update <pid> <target_dir> <staged_dir> <rollback_dir> <version> --exe-sha256 <hash> --from-version <version>`. The file is checked again and held against changes until it has started.
  4. Waits for the running process to exit, backs up current `glass_shell.exe` to `Updates/rollback/`, replaces binaries while preserving `Data/` and `portable.mode`, checks the copied `.exe` against the same hash right before it replaces the old one, and restarts.
  5. Writes the result to `Data/Config/update_history.toml`. `Failed`: a check or the replacement failed, the old `.exe` was not touched and is started again. `Pending`: the files are in place. The new version changes it to `Installed` once its shell is up. If it never starts, `Updates/rollback/glass_shell.exe` is the old one, to be copied back by hand.

## Configuring Release Signing Keypair

1. Generate an ECDSA P-256 keypair outside the repository:
   `powershell -ExecutionPolicy Bypass -File .\scripts\sign-manifest.ps1 -GenerateKeyPair -PrivateKeyOut ..\glassshell-signing-private.b64`
2. Paste the printed Public Key Base64 into `RELEASE_SIGNING_PUBLIC_KEY_B64` in `crates/core/src/meta.rs`.
3. Store the contents of `glassshell-signing-private.b64` in GitHub Repository -> Settings -> Secrets and variables -> Actions -> `RELEASE_SIGNING_PRIVATE_KEY_B64`, then delete the local private key file or store it offline securely.

## Remaining Risk Until Configured

- Until `RELEASE_SIGNING_PUBLIC_KEY_B64` is populated and `RELEASE_SIGNING_PRIVATE_KEY_B64` is added to GitHub Secrets, release integrity relies on GitHub HTTPS transport + `SHA256SUMS.txt` / unsigned `release-manifest.toml`.
- Authenticode executable signing remains optional until the owner acquires a Windows code-signing certificate (`WINDOWS_SIGN_CERT_PFX`).
