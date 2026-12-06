# Release artifact integrity gate. Verifies that the manifest matches the
# actual binaries and, when present, the development signature.
param(
    [string]$Manifest = 'dist\manifest.json',
    [string]$Signature = 'dist\manifest.sig',
    [string]$PublicKey = 'docs\release-verify-key.xml'
)

$ErrorActionPreference = 'Stop'
if (-not (Test-Path -LiteralPath $Manifest)) { Write-Error 'Gate failed: manifest missing'; exit 1 }
$data = Get-Content -LiteralPath $Manifest -Raw | ConvertFrom-Json
$checked = 0
foreach ($artifact in $data.artifacts) {
    $path = Join-Path 'target\release' $artifact.name
    if (-not (Test-Path -LiteralPath $path)) { Write-Error "Gate failed: artifact missing: $path"; exit 1 }
    $actual = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($actual -ne $artifact.sha256) { Write-Error "Gate failed: hash mismatch: $($artifact.name)"; exit 1 }
    if ([int64]$artifact.bytes -ne (Get-Item -LiteralPath $path).Length) {
        Write-Error "Gate failed: size mismatch: $($artifact.name)"; exit 1
    }
    $checked++
}
if ($checked -eq 0) { Write-Error 'Gate failed: manifest has no artifacts'; exit 1 }
Write-Output "ARTIFACT_HASHES_OK=$checked"

if ((Test-Path -LiteralPath $Signature) -and (Test-Path -LiteralPath $PublicKey)) {
    powershell -ExecutionPolicy Bypass -File .\scripts\dev_signing.ps1 -Action Verify -Manifest $Manifest -Signature $Signature -PublicKey $PublicKey
    if ($LASTEXITCODE -ne 0) { Write-Error 'Gate failed: development signature invalid'; exit 1 }
} else {
    Write-Output 'SIGNATURE_NOT_PRESENT (development preview only)'
}
Write-Output 'RELEASE_CHECK_PASSED'
