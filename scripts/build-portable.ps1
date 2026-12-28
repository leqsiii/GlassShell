param(
    [string]$TargetExe = "",
    [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
Set-Location $RepoRoot

$CargoToml = Get-Content (Join-Path $RepoRoot "Cargo.toml") -Raw
if ($CargoToml -match 'version\s*=\s*"([^"]+)"') {
    $Version = $Matches[1]
} else {
    throw "Could not parse workspace version from Cargo.toml"
}

$BuildSw = [System.Diagnostics.Stopwatch]::StartNew()
if (-not $SkipBuild -and [string]::IsNullOrWhiteSpace($TargetExe)) {
    Write-Host "Building GlassShell v$Version (release)..."
    cargo build --locked --release
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build --release failed with exit code $LASTEXITCODE"
    }
}
$BuildSw.Stop()

if ([string]::IsNullOrWhiteSpace($TargetExe)) {
    $TargetExe = Join-Path $RepoRoot "target\release\glass_shell.exe"
}
if (-not (Test-Path $TargetExe)) {
    throw "Release binary not found at $TargetExe"
}

$DistRoot = Join-Path $RepoRoot "dist"
$PkgName = "GlassShell-v$Version-Windows-x64-Portable"
$PkgDir = Join-Path $DistRoot $PkgName
$ZipPath = Join-Path $DistRoot "$PkgName.zip"
$SumsPath = Join-Path $DistRoot "SHA256SUMS.txt"
$ManifestPath = Join-Path $DistRoot "release-manifest.toml"

if (Test-Path $PkgDir) { Remove-Item -Recurse -Force $PkgDir }
if (Test-Path $ZipPath) { Remove-Item -Force $ZipPath }
New-Item -ItemType Directory -Force -Path $PkgDir | Out-Null

Copy-Item $TargetExe (Join-Path $PkgDir "glass_shell.exe")
Set-Content -Path (Join-Path $PkgDir "portable.mode") -Value "portable=1`nversion=$Version" -Encoding UTF8

foreach ($doc in @("README.md", "LICENSE", "THIRD_PARTY_NOTICES.md", "CHANGELOG.md")) {
    $src = Join-Path $RepoRoot $doc
    if (Test-Path $src) {
        Copy-Item $src (Join-Path $PkgDir $doc)
    }
}

$DataReadmeDir = Join-Path $PkgDir "Data"
New-Item -ItemType Directory -Force -Path $DataReadmeDir | Out-Null
Set-Content -Path (Join-Path $DataReadmeDir "PORTABLE_DATA.txt") -Value "GlassShell Portable user data (Config, Backups, Cache, Logs, Themes, Profiles, Wallpapers) is stored here." -Encoding UTF8

$WallpapersSrc = Join-Path $RepoRoot "assets\wallpapers"
if (Test-Path $WallpapersSrc) {
    $WallpapersDst = Join-Path $PkgDir "Wallpapers"
    New-Item -ItemType Directory -Force -Path $WallpapersDst | Out-Null
    Copy-Item -Path (Join-Path $WallpapersSrc "*.jpg") -Destination $WallpapersDst -Force
}

Add-Type -AssemblyName System.IO.Compression.FileSystem
[System.IO.Compression.ZipFile]::CreateFromDirectory($PkgDir, $ZipPath, [System.IO.Compression.CompressionLevel]::Optimal, $false)

$ExeHash = (Get-FileHash -Path (Join-Path $PkgDir "glass_shell.exe") -Algorithm SHA256).Hash.ToLowerInvariant()
$ZipHash = (Get-FileHash -Path $ZipPath -Algorithm SHA256).Hash.ToLowerInvariant()
$ExeSize = (Get-Item $TargetExe).Length
$ZipSize = (Get-Item $ZipPath).Length
$IsPrerelease = if ($Version.Contains("-")) { "true" } else { "false" }

$ManifestContent = @"
schema_version = 1
app_name = "GlassShell"
version = "$Version"
tag = "v$Version"
prerelease = $IsPrerelease

[[assets]]
name = "$PkgName.zip"
architecture = "Windows-x64"
size = $ZipSize
sha256 = "$ZipHash"

[[assets]]
name = "glass_shell.exe"
architecture = "Windows-x64"
size = $ExeSize
sha256 = "$ExeHash"
"@
$utf8NoBom = New-Object System.Text.UTF8Encoding($false)
[IO.File]::WriteAllText($ManifestPath, $ManifestContent, $utf8NoBom)

$ManifestHash = (Get-FileHash -Path $ManifestPath -Algorithm SHA256).Hash.ToLowerInvariant()

@(
    "$ZipHash  $PkgName.zip"
    "$ExeHash  glass_shell.exe"
    "$ManifestHash  release-manifest.toml"
) | Set-Content -Path $SumsPath -Encoding ASCII

Write-Host "Build elapsed: $([math]::Round($BuildSw.Elapsed.TotalSeconds, 2)) s"
Write-Host "Executable:    $TargetExe ($ExeSize bytes)"
Write-Host "Portable ZIP:  $ZipPath ($ZipSize bytes)"
Write-Host "Manifest TOML: $ManifestPath"
Write-Host "SHA256SUMS:    $SumsPath"
Write-Host "ZIP SHA-256:   $ZipHash"
