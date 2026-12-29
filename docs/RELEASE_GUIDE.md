# Release Guide: Publishing a New Version of GlassShell

Version numbers follow **Semantic Versioning** (`MAJOR.MINOR.PATCH`, optionally `-beta.1` for prereleases).
The **single source of truth** is `[workspace.package].version` in root `Cargo.toml`.

## One-Time Repository Setup (Before First Release)

1. **Generate an ECDSA P-256 signing key pair** (offline, outside the git repo):
   ```powershell
   ./scripts/sign-manifest.ps1 -GenerateKeyPair -PrivateKeyOut ..\glassshell-signing-private.b64
   ```
   The private key goes only to that file. It is never printed, and a path inside the repository is refused.
2. **Embed the public key** in `crates/core/src/meta.rs` (`RELEASE_SIGNING_PUBLIC_KEY_B64`).
   - **NEVER** commit the private key (`*.key`, `*.pem`, `*private*key*`, `release-signing*` are blocked by `.gitignore` and scanned in CI).
3. **Store the private key as a GitHub Actions Secret**:
   - Repository **Settings → Secrets and variables → Actions → New repository secret**
   - Name: `RELEASE_SIGNING_PRIVATE_KEY`
   - Value: the contents of that file (Base64 CNG private key blob, `ECS2`)
4. **Enable GitHub Discussions**:
   - Repository **Settings → Features → Discussions** (used by the in-app **Discussions** button and issue template `config.yml`).

## Release Checklist

1. **Develop & verify locally**:
   ```powershell
   cargo fmt --all -- --check
   cargo check --workspace --all-targets
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   ./scripts/build-portable.ps1
   .\target\release\glass_shell.exe --version
   .\target\release\glass_shell.exe --check-portable
   ```
   *(Optional local signature test with your private key in `$env:RELEASE_SIGNING_PRIVATE_KEY`:)*
   ```powershell
   ./scripts/sign-manifest.ps1 -Sign -ManifestPath ./dist/release-manifest.toml
   ./scripts/sign-manifest.ps1 -Verify -ManifestPath ./dist/release-manifest.toml
   ```
2. **Bump centralized version** in `Cargo.toml`:
   ```toml
   [workspace.package]
   version = "X.Y.Z"
   ```
3. **Update `CHANGELOG.md`** with accurate changes for `[X.Y.Z]`, the What's New list (`crates/core/src/whats_new.rs`), "New in" in `README.md` and the version in `site/index.html`.
4. **Commit & push to `main`**:
   ```powershell
   git add Cargo.toml Cargo.lock CHANGELOG.md
   git commit -m "release: vX.Y.Z"
   git push origin main
   ```
5. **Create & push the release tag** (must match `Cargo.toml` version prefixed with `v`):
   ```powershell
   git tag vX.Y.Z
   git push origin vX.Y.Z
   ```
6. **Monitor GitHub Actions**:
   - `.github/workflows/release.yml` checks that the tag exists, points to the commit of the run and matches `Cargo.toml`, runs `cargo test --workspace`, builds the `x86_64-pc-windows-msvc` and `aarch64-pc-windows-msvc` release binaries, runs `./scripts/build-portable.ps1` for both, signs & verifies `dist/release-manifest.toml` → `dist/release-manifest.sig` using `secrets.RELEASE_SIGNING_PRIVATE_KEY`, and hands the packages over. A second job repeats the tests and starts the ARM64 package on a Windows ARM64 runner. Only then the last job, the only one that may write to the repository, publishes the GitHub Release (tags containing `-` are marked as GitHub Prerelease for the `Beta` update channel).
   - To run it by hand, choose the tag, not a branch, under *Use workflow from*. A release that already has a signed package is never replaced: publish a new version.
7. **Verify Release Assets & In-App Updater**:
   - Confirm the GitHub Release contains all 5 assets:
     - `GlassShell-vX.Y.Z-Windows-x64-Portable.zip`
     - `GlassShell-vX.Y.Z-Windows-ARM64-Portable.zip`
     - `SHA256SUMS.txt`
     - `release-manifest.toml`
     - `release-manifest.sig`
   - Open an existing Portable instance → **Settings → Updates & About → Check for Updates** → verify the release is detected, `SHA-256` + `ECDSA P-256` verified, and applied with `Data/` preserved.

## Microsoft Store Package

The Store version is the same `glass_shell.exe` in an MSIX. `crates/win_shell/src/package.rs` finds out at run time that it is in a package. The differences:

| | Portable | Store |
|---|---|---|
| Data | `Data/` beside the exe | `%LOCALAPPDATA%\Packages\<family name>\LocalState` |
| Start with Windows | `HKCU\...\Run` | startup task in the manifest |
| Updates | own signed updater | Microsoft Store |
| Desktop menu entry | yes | no, it would stay after an uninstall |
| Windows' own switches (dark theme, transparency, Night light, taskbar buttons) | switched in GlassShell | open the page in Windows Settings |
| Oldest Windows | 10 1809 | 10 1903, the `MinVersion` of the manifest |

1. The **Store package** workflow runs for every release tag. Download `GlassShell-Store` from it: it holds the x64 and the ARM64 `.msix`. On a PC with the Windows SDK, `./scripts/build-msix.ps1` does the same.
2. Test it first. Turn on Developer Mode in Windows, then:
   ```powershell
   ./scripts/build-msix.ps1 -LayoutOnly
   Add-AppxPackage -Register .\dist\msix-layout\AppxManifest.xml
   ```
   Close the portable copy before the start: only one GlassShell runs at a time. Remove the test with `Get-AppxPackage leqsiii.GlassShell | Remove-AppxPackage`.
3. Upload both unsigned `.msix` files in one submission in Partner Center: the Store gives each PC its own. If one is left out, those PCs stay on the old version. Microsoft signs it. Each upload needs a higher version in `Cargo.toml`.
4. Partner Center asks why the package needs `runFullTrust`: it is a desktop app. Do not add `unvirtualizedResources` again: certification refused it (policy 10.6.3, 2026-12-24). A registry write from the package lands in a private copy, so new code that writes there asks `package::blocks_registry_write` first.
