# Builds the Microsoft Store package. The same glass_shell.exe as in the portable ZIP.
#   ./scripts/build-msix.ps1                 dist\GlassShell-v<version>-Store-x64.msix (needs the Windows 10/11 SDK)
#   ./scripts/build-msix.ps1 -Arch arm64 -TargetExe <exe>   the ARM64 package from a ready build
#   ./scripts/build-msix.ps1 -LayoutOnly     only the folder, for a local test with Add-AppxPackage -Register
# The package is not signed: Microsoft signs it after certification.
param(
    [string]$TargetExe = "",
    [ValidateSet("x64", "arm64")][string]$Arch = "x64",
    [switch]$SkipBuild,
    [switch]$LayoutOnly
)

$ErrorActionPreference = "Stop"
$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
Set-Location $RepoRoot

if ((Get-Content "Cargo.toml" -Raw) -notmatch '(?m)^version\s*=\s*"(\d+\.\d+\.\d+)"') {
    throw "Could not parse a plain x.y.z workspace version from Cargo.toml"
}
$Version = $Matches[1]
if ($Arch -eq "arm64" -and [string]::IsNullOrWhiteSpace($TargetExe)) { throw "-Arch arm64 needs -TargetExe" }

if (-not $SkipBuild -and [string]::IsNullOrWhiteSpace($TargetExe)) {
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw "cargo build --release failed with exit code $LASTEXITCODE" }
}
if ([string]::IsNullOrWhiteSpace($TargetExe)) { $TargetExe = "target\release\glass_shell.exe" }
if (-not (Test-Path -LiteralPath $TargetExe)) { throw "Release binary not found at $TargetExe" }

$Layout = Join-Path $RepoRoot "dist\msix-layout"
if (Test-Path -LiteralPath $Layout) { Remove-Item -LiteralPath $Layout -Recurse -Force }
New-Item -ItemType Directory -Force -Path (Join-Path $Layout "Wallpapers") | Out-Null

Copy-Item -LiteralPath $TargetExe -Destination (Join-Path $Layout "glass_shell.exe")
Copy-Item -Path "packaging\msix\Assets" -Destination $Layout -Recurse
Copy-Item -Path "assets\wallpapers\*.jpg" -Destination (Join-Path $Layout "Wallpapers")
foreach ($doc in "LICENSE", "THIRD_PARTY_NOTICES.md") { Copy-Item -LiteralPath $doc -Destination $Layout }

# The Store keeps the fourth number for itself, so it is always 0.
$Manifest = [IO.File]::ReadAllText((Join-Path $RepoRoot "packaging\msix\AppxManifest.xml")).Replace("{VERSION}", "$Version.0").Replace("{ARCH}", $Arch)
[IO.File]::WriteAllText((Join-Path $Layout "AppxManifest.xml"), $Manifest)
[xml]$Manifest | Out-Null

if ($LayoutOnly) {
    Write-Host "Layout ready: $Layout"
    return
}

function Find-SdkTool([string]$Name) {
    $tool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\$Name" -ErrorAction SilentlyContinue |
        Sort-Object { [version]$_.Directory.Parent.Name } -Descending | Select-Object -First 1
    if (-not $tool) { throw "$Name not found. Install the Windows 10/11 SDK, or use -LayoutOnly." }
    $tool.FullName
}
$MakePri = Find-SdkTool "makepri.exe"
$MakeAppx = Find-SdkTool "makeappx.exe"

# resources.pri lets Windows pick the icon by size and draw it without a plate.
$PriConfig = Join-Path $RepoRoot "dist\priconfig.xml"
& $MakePri createconfig /cf $PriConfig /dq en-US /pv 10.0.0 /o
if ($LASTEXITCODE -ne 0) { throw "makepri createconfig failed with exit code $LASTEXITCODE" }
& $MakePri new /pr $Layout /cf $PriConfig /mn (Join-Path $Layout "AppxManifest.xml") /of (Join-Path $Layout "resources.pri") /o
if ($LASTEXITCODE -ne 0) { throw "makepri new failed with exit code $LASTEXITCODE" }

$Msix = Join-Path $RepoRoot "dist\GlassShell-v$Version-Store-$Arch.msix"
& $MakeAppx pack /d $Layout /p $Msix /o
if ($LASTEXITCODE -ne 0) { throw "makeappx pack failed with exit code $LASTEXITCODE" }
Write-Host "Package ready: $Msix"
