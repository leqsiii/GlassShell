# Security Policy

## Reporting a Vulnerability

If you discover a security vulnerability in GlassShell, please **do not** open a public GitHub issue with exploit details.

Instead, report it privately via GitHub Security Advisories on `https://github.com/leqsiii/GlassShell/security/advisories/new` (or contact the repository maintainer `@leqsiii`).

## Security Design Principles

- **HTTPS-only Updates**: The in-app updater uses Windows `WinHTTP` with `WINHTTP_FLAG_SECURE` and restricts official downloads to `api.github.com`, `github.com`, `objects.githubusercontent.com`, and `release-assets.githubusercontent.com`.
- **Integrity Verification**: Downloaded portable release ZIPs are checked against file size and `SHA256SUMS.txt` using Windows `BCrypt` SHA-256 before extraction.
- **Unsigned Binary Transparency**: Current official portable releases are **unsigned** (no Authenticode code-signing certificate). Note that while SHA-256 protects against corrupted or truncated transfers, an unsigned checksum hosted alongside the release does not independently establish publisher identity until Authenticode signing is configured.
- **Archive Safety**: Internal ZIP backup reader rejects path traversal (`..`, drive letters, rooted paths) and verifies CRC-32 on every entry.
- **Diagnostic Privacy**: Logs and exported diagnostic ZIPs automatically redact Windows user profile names (`C:\Users\<USER>\`) and common token prefixes.
- **Zero Telemetry**: GlassShell collects no analytics, crash uploads, or background tracking.
