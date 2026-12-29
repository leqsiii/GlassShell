# Packs GlassShell into dist\: a ZIP, release-manifest.toml and SHA256SUMS.txt.
#   -TargetExe        a ready x64 build; without it the script builds one
#   -TargetExeArm64   a ready ARM64 build: a second ZIP in the same manifest
param(
    [string]$TargetExe = "",
    [string]$TargetExeArm64 = "",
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
$Packages = @(@{ Arch = "Windows-x64"; Exe = $TargetExe })
if (-not [string]::IsNullOrWhiteSpace($TargetExeArm64)) {
    $Packages += @{ Arch = "Windows-ARM64"; Exe = $TargetExeArm64 }
}
foreach ($pkg in $Packages) {
    if (-not (Test-Path $pkg.Exe)) { throw "Release binary not found at $($pkg.Exe)" }
    # The machine type in the PE header: a mixed-up path would ship a program that does not start.
    $bytes = [IO.File]::ReadAllBytes((Resolve-Path $pkg.Exe).Path)
    $machine = [BitConverter]::ToUInt16($bytes, [BitConverter]::ToInt32($bytes, 0x3C) + 4)
    $expected = if ($pkg.Arch -eq "Windows-ARM64") { 0xAA64 } else { 0x8664 }
    if ($machine -ne $expected) { throw "$($pkg.Exe) is not a $($pkg.Arch) program" }
}

$DistRoot = Join-Path $RepoRoot "dist"
$SumsPath = Join-Path $DistRoot "SHA256SUMS.txt"
$ManifestPath = Join-Path $DistRoot "release-manifest.toml"
$IsPrerelease = if ($Version.Contains("-")) { "true" } else { "false" }

Add-Type -AssemblyName System.IO.Compression.FileSystem

$ManifestContent = @"
schema_version = 1
app_name = "GlassShell"
version = "$Version"
tag = "v$Version"
prerelease = $IsPrerelease
"@
$Sums = @()

foreach ($pkg in $Packages) {
    $PkgName = "GlassShell-v$Version-$($pkg.Arch)-Portable"
    $PkgDir = Join-Path $DistRoot $PkgName
    $ZipPath = Join-Path $DistRoot "$PkgName.zip"

    if (Test-Path $PkgDir) { Remove-Item -Recurse -Force $PkgDir }
    if (Test-Path $ZipPath) { Remove-Item -Force $ZipPath }
    New-Item -ItemType Directory -Force -Path $PkgDir | Out-Null

    Copy-Item $pkg.Exe (Join-Path $PkgDir "glass_shell.exe")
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

    [System.IO.Compression.ZipFile]::CreateFromDirectory($PkgDir, $ZipPath, [System.IO.Compression.CompressionLevel]::Optimal, $false)

    $ExeHash = (Get-FileHash -Path (Join-Path $PkgDir "glass_shell.exe") -Algorithm SHA256).Hash.ToLowerInvariant()
    $ZipHash = (Get-FileHash -Path $ZipPath -Algorithm SHA256).Hash.ToLowerInvariant()
    $ExeSize = (Get-Item $pkg.Exe).Length
    $ZipSize = (Get-Item $ZipPath).Length

    $ManifestContent += @"


[[assets]]
name = "$PkgName.zip"
architecture = "$($pkg.Arch)"
size = $ZipSize
sha256 = "$ZipHash"

[[assets]]
name = "glass_shell.exe"
architecture = "$($pkg.Arch)"
size = $ExeSize
sha256 = "$ExeHash"
"@
    $Sums += "$ZipHash  $PkgName.zip"
    Write-Host "Portable ZIP:  $ZipPath ($ZipSize bytes, exe $ExeSize bytes)"
    Write-Host "ZIP SHA-256:   $ZipHash"
}

$utf8NoBom = New-Object System.Text.UTF8Encoding($false)
[IO.File]::WriteAllText($ManifestPath, $ManifestContent, $utf8NoBom)

$ManifestHash = (Get-FileHash -Path $ManifestPath -Algorithm SHA256).Hash.ToLowerInvariant()

# Only the files of the release: both packages hold a glass_shell.exe, the manifest tells them apart.
$Sums + "$ManifestHash  release-manifest.toml" | Set-Content -Path $SumsPath -Encoding ASCII

Write-Host "Build elapsed: $([math]::Round($BuildSw.Elapsed.TotalSeconds, 2)) s"
Write-Host "Manifest TOML: $ManifestPath"
Write-Host "SHA256SUMS:    $SumsPath"
