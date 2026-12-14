# Release Guide — Publishing a New Version of GlassShell

Version numbers follow **Semantic Versioning** (`MAJOR.MINOR.PATCH`, optionally `-beta.1` for prereleases).
The **single source of truth** is `[workspace.package].version` in root `Cargo.toml`.

## Release Checklist

1. **Develop & test locally**:
   ```powershell
   cargo test --workspace
   ./scripts/build-portable.ps1
   ```
2. **Bump centralized version** in `Cargo.toml`:
   ```toml
   [workspace.package]
   version = "1.0.1"
   ```
3. **Update `CHANGELOG.md`** with accurate changes for `[1.0.1]`.
4. **Commit & push to `main`**:
   ```powershell
   git add Cargo.toml Cargo.lock CHANGELOG.md
   git commit -m "release: v1.0.1"
   git push origin main
   ```
5. **Create & push the release tag** (must match `Cargo.toml` version prefixed with `v`):
   ```powershell
   git tag v1.0.1
   git push origin v1.0.1
   ```
6. **Monitor GitHub Actions**:
   - `.github/workflows/release.yml` validates tag vs `Cargo.toml`, runs `cargo test --workspace`, builds `x86_64-pc-windows-msvc` release, packages `GlassShell-v1.0.1-Windows-x64-Portable.zip` + `SHA256SUMS.txt`, and creates the GitHub Release (tags containing `-` are marked as GitHub Prerelease for the `Beta` update channel).
7. **Verify discovery**:
   - Open an installed `v1.0.0` Portable instance → **Settings → Updates & About → Check for Updates** → verify `v1.0.1` is detected, downloaded, SHA-256 verified, and applied with `Data/` preserved.
