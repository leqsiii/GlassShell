# Contributing to GlassShell

Thank you for your interest in contributing to GlassShell!

## Development Setup

1. Install [Rust](https://rustup.rs/) on Windows 10/11 (x64 or ARM64).
2. Clone the repository:
   ```powershell
   git clone https://github.com/leqsiii/GlassShell.git
   cd GlassShell
   ```
3. Run the same checks as CI, then build:
   ```powershell
   cargo fmt --all -- --check
   cargo check --workspace --all-targets
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   ./scripts/build-portable.ps1
   ```

## Engineering Guidelines

- **Zero hardcoded personal paths**: never embed `C:\Users\<name>\` or absolute machine-specific paths in code or defaults.
- **Portable-First**: store runtime state through `glass_core::paths` (`Data/`), never assume Administrator rights, and keep Windows integrations strictly opt-in.
- **Safe Registry Practices**: never scan or remove unverified registry keys.
- **Zero hidden telemetry**: keep network activity strictly transparent and limited to user-initiated/configured GitHub release checks.
- **Testing**: add unit tests for new pure-Rust logic in `glass_core` and Win32 parsers/crypto in `glass_win_shell`.

## Submitting Pull Requests

Use the provided Pull Request template and ensure `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test --workspace` and `scripts/build-portable.ps1` succeed cleanly.
