param(
    [switch]$GenerateKeyPair,
    [string]$PrivateKeyOut = "",
    [switch]$Sign,
    [switch]$Verify,
    [string]$ManifestPath = "dist\release-manifest.toml",
    [string]$SignaturePath = "dist\release-manifest.sig",
    [string]$PrivateKeyBase64 = "",
    [string]$PublicKeyBase64 = ""
)

$ErrorActionPreference = "Stop"

if ($GenerateKeyPair) {
    # The console ends up in logs and in the history of the terminal: the key goes only to a file.
    if ([string]::IsNullOrWhiteSpace($PrivateKeyOut)) {
        throw "Pass -PrivateKeyOut with a file outside the repository: the private key is never printed"
    }
    $PrivateKeyOut = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($PrivateKeyOut)
    $repoRoot = (Split-Path -Parent $PSScriptRoot).TrimEnd('\') + '\'
    if ($PrivateKeyOut.StartsWith($repoRoot, [StringComparison]::OrdinalIgnoreCase)) {
        throw "The private key must be saved outside the repository: $PrivateKeyOut"
    }
    if (Test-Path -LiteralPath $PrivateKeyOut) {
        throw "File already exists, an old key is not overwritten: $PrivateKeyOut"
    }
    $params = New-Object System.Security.Cryptography.CngKeyCreationParameters
    $params.ExportPolicy = [System.Security.Cryptography.CngExportPolicies]::AllowPlaintextExport
    $key = [System.Security.Cryptography.CngKey]::Create(
        [System.Security.Cryptography.CngAlgorithm]::ECDsaP256,
        # Plain $null becomes an empty name, and the key would stay in the key store of Windows.
        [NullString]::Value,
        $params
    )
    try {
        $pubBlob = $key.Export([System.Security.Cryptography.CngKeyBlobFormat]::EccPublicBlob)
        $privBlob = $key.Export([System.Security.Cryptography.CngKeyBlobFormat]::EccPrivateBlob)
        $pubB64 = [Convert]::ToBase64String($pubBlob)
        $privB64 = [Convert]::ToBase64String($privBlob)

        Write-Host "=== GlassShell Release Signing Keypair (Windows CNG ECDSA P-256) ==="
        Write-Host "1. Embed this public key in crates/core/src/meta.rs (RELEASE_SIGNING_PUBLIC_KEY_B64):"
        Write-Host $pubB64
        Write-Host ""
        $dir = Split-Path -Parent $PrivateKeyOut
        if ($dir -and -not (Test-Path -LiteralPath $dir)) {
            New-Item -ItemType Directory -Force -Path $dir | Out-Null
        }
        # Only this user may read it. The rights are set before the key is written.
        New-Item -ItemType File -Path $PrivateKeyOut | Out-Null
        $acl = New-Object Security.AccessControl.FileSecurity
        $acl.SetAccessRuleProtection($true, $false)
        $acl.AddAccessRule((New-Object Security.AccessControl.FileSystemAccessRule(
            [Security.Principal.WindowsIdentity]::GetCurrent().User, "FullControl", "Allow")))
        Set-Acl -LiteralPath $PrivateKeyOut -AclObject $acl -ErrorAction Stop
        Set-Content -LiteralPath $PrivateKeyOut -Value $privB64 -Encoding ASCII -NoNewline
        Write-Host "2. Private key saved outside the repository to: $PrivateKeyOut"
        Write-Host "   Upload its contents to GitHub Actions Secret: RELEASE_SIGNING_PRIVATE_KEY_B64"
    } finally {
        $key.Dispose()
    }
    exit 0
}

if ($Sign) {
    $privB64 = if (-not [string]::IsNullOrWhiteSpace($PrivateKeyBase64)) {
        $PrivateKeyBase64.Trim()
    } elseif (-not [string]::IsNullOrWhiteSpace($env:RELEASE_SIGNING_PRIVATE_KEY_B64)) {
        $env:RELEASE_SIGNING_PRIVATE_KEY_B64.Trim()
    } elseif (-not [string]::IsNullOrWhiteSpace($env:RELEASE_SIGNING_PRIVATE_KEY)) {
        $env:RELEASE_SIGNING_PRIVATE_KEY.Trim()
    } else {
        throw "Private key missing: pass -PrivateKeyBase64 or set RELEASE_SIGNING_PRIVATE_KEY / RELEASE_SIGNING_PRIVATE_KEY_B64"
    }
    if (-not (Test-Path $ManifestPath)) {
        throw "Manifest not found: $ManifestPath"
    }
    $manifestBytes = [IO.File]::ReadAllBytes((Resolve-Path $ManifestPath))
    $privBytes = [Convert]::FromBase64String($privB64)
    $cngKey = [System.Security.Cryptography.CngKey]::Import(
        $privBytes,
        [System.Security.Cryptography.CngKeyBlobFormat]::EccPrivateBlob
    )
    $ecdsa = New-Object System.Security.Cryptography.ECDsaCng($cngKey)
    try {
        $sig = $ecdsa.SignData($manifestBytes, [System.Security.Cryptography.HashAlgorithmName]::SHA256)
        $sigB64 = [Convert]::ToBase64String($sig)
        Set-Content -Path $SignaturePath -Value $sigB64 -Encoding ASCII -NoNewline
        Write-Host "Signed $ManifestPath -> $SignaturePath ($($sig.Length) bytes raw ECDSA P-256)"
    } finally {
        $ecdsa.Dispose()
        $cngKey.Dispose()
    }
    exit 0
}

if ($Verify) {
    if (-not (Test-Path $ManifestPath)) { throw "Manifest not found: $ManifestPath" }
    if (-not (Test-Path $SignaturePath)) { throw "Signature not found: $SignaturePath" }
    $pubB64 = $PublicKeyBase64.Trim()
    if ([string]::IsNullOrWhiteSpace($pubB64)) {
        $metaPath = Join-Path (Resolve-Path (Join-Path $PSScriptRoot "..")) "crates\core\src\meta.rs"
        if (Test-Path $metaPath) {
            $metaRaw = Get-Content $metaPath -Raw
            if ($metaRaw -match 'RELEASE_SIGNING_PUBLIC_KEY_B64\s*:\s*&str\s*=\s*"([^"]+)"') {
                $pubB64 = $Matches[1].Trim()
            }
        }
    }
    if ([string]::IsNullOrWhiteSpace($pubB64)) {
        throw "PublicKeyBase64 is required for -Verify (or embed RELEASE_SIGNING_PUBLIC_KEY_B64 in crates/core/src/meta.rs)"
    }
    $manifestBytes = [IO.File]::ReadAllBytes((Resolve-Path $ManifestPath))
    $sigBytes = [Convert]::FromBase64String((Get-Content $SignaturePath -Raw).Trim())
    $pubBytes = [Convert]::FromBase64String($pubB64)
    $cngKey = [System.Security.Cryptography.CngKey]::Import(
        $pubBytes,
        [System.Security.Cryptography.CngKeyBlobFormat]::EccPublicBlob
    )
    $ecdsa = New-Object System.Security.Cryptography.ECDsaCng($cngKey)
    try {
        $ok = $ecdsa.VerifyData($manifestBytes, $sigBytes, [System.Security.Cryptography.HashAlgorithmName]::SHA256)
        if (-not $ok) {
            throw "ECDSA P-256 signature verification FAILED for $ManifestPath"
        }
        Write-Host "ECDSA P-256 signature OK for $ManifestPath"
    } finally {
        $ecdsa.Dispose()
        $cngKey.Dispose()
    }
    exit 0
}

throw "Specify one action: -GenerateKeyPair, -Sign, or -Verify"
