# Security Policy

## Reporting a Vulnerability

If you discover a security vulnerability in GlassShell, please **do not** open a public GitHub issue with exploit details.

Instead, report it privately via GitHub Security Advisories at `https://github.com/leqsiii/GlassShell/security/advisories/new` (or contact the repository maintainer `@leqsiii`).

## Security Design Principles

- **HTTPS-Only Updates & Host Allowlist**: The in-app updater uses Windows `WinHTTP` with `WINHTTP_FLAG_SECURE` and restricts official release metadata and asset downloads to `api.github.com`, `github.com`, `objects.githubusercontent.com`, and `release-assets.githubusercontent.com` (re-validating hosts across redirects).
- **Cryptographic Release Verification (`SHA-256` + `ECDSA P-256`)**: Official releases include `SHA256SUMS.txt`, `release-manifest.toml`, and a detached **ECDSA P-256** signature (`release-manifest.sig`). GlassShell embeds the official release signing public key (`RELEASE_SIGNING_PUBLIC_KEY_B64`) and verifies both the archive `SHA-256` digest and the manifest's `ECDSA P-256` signature via native Windows CNG (`BCrypt`) before extracting or staging any update.
- **Unsigned Binary (Authenticode) Transparency**: Official `glass_shell.exe` release binaries are currently **not** signed with a paid Microsoft Authenticode code-signing certificate, so Windows SmartScreen may display an *"Unknown publisher"* warning on first launch. While `ECDSA P-256` + `SHA-256` verifies integrity and release authenticity for in-app updates, initial downloads from GitHub Releases can also be verified manually against `SHA256SUMS.txt` and `release-manifest.sig` using `./scripts/sign-manifest.ps1 -Verify`.
- **Archive & Filesystem Safety**: Internal ZIP backup and update extractors enforce entry-count and decompressed-byte bounds, verify CRC-32 checksums, reject path traversal (`..`, drive letters, rooted paths, NUL bytes, reserved device names), and never follow NTFS symlinks or junctions during cleanup or sizing.
- **Diagnostic Privacy & Redaction**: Rolling logs (`Data/Logs/glass_shell.log`) and exported diagnostics ZIPs automatically redact Windows user profile names (`C:\Users\<USER>\`) and common credential/token prefixes before writing to disk. The diagnostics ZIP holds only switches, numbers and choices from the settings: names of apps, paths, launch arguments, places and lists are left out.
- **Zero Telemetry & Zero DLL Injection**: GlassShell collects no analytics, crash uploads, or background tracking, runs without Administrator privileges, and never injects DLLs into `explorer.exe` or other Windows processes.
