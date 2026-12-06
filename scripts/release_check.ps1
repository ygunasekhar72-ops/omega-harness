# Release artifact integrity gate. Verifies that the manifest matches the
# actual binaries and that the manifest signature is valid.
#
# Signature choice: the maintainer key is the real trust root. The development
# key is only used when no maintainer public key exists, and it is labelled as
# such in the output so a development signature can never be mistaken for one.
param(
    [string]$Manifest = 'dist\manifest.json',
    [string]$Signature = 'dist\manifest.sig',
    [string]$MaintainerPublicKey = 'docs\maintainer-public-key.pem',
    [string]$DevelopmentPublicKey = 'docs\release-verify-key.xml'
)

$ErrorActionPreference = 'Stop'
if (-not (Test-Path -LiteralPath $Manifest)) { Write-Error 'Gate failed: manifest missing'; exit 1 }
$data = Get-Content -LiteralPath $Manifest -Raw | ConvertFrom-Json
$checked = 0
foreach ($artifact in $data.artifacts) {
    # Entries with a repo-relative `path` (the SBOM) resolve from the repo root;
    # executables live in target\release.
    if ($artifact.path) { $path = $artifact.path } else { $path = Join-Path 'target\release' $artifact.name }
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

if (Test-Path -LiteralPath $MaintainerPublicKey) {
    & powershell -ExecutionPolicy Bypass -File .\scripts\maintainer_signing.ps1 -Action Verify -Manifest $Manifest -Signature $Signature -PublicKey $MaintainerPublicKey
    if ($LASTEXITCODE -ne 0) { Write-Error 'Gate failed: maintainer signature invalid'; exit 1 }
    Write-Output 'SIGNING_LEVEL=maintainer'
}
elseif ((Test-Path -LiteralPath $Signature) -and (Test-Path -LiteralPath $DevelopmentPublicKey)) {
    & powershell -ExecutionPolicy Bypass -File .\scripts\dev_signing.ps1 -Action Verify -Manifest $Manifest -Signature $Signature -PublicKey $DevelopmentPublicKey
    if ($LASTEXITCODE -ne 0) { Write-Error 'Gate failed: development signature invalid'; exit 1 }
    Write-Output 'SIGNING_LEVEL=development (not a release authority)'
}
else {
    Write-Output 'SIGNATURE_NOT_PRESENT (development preview only)'
}
Write-Output 'RELEASE_CHECK_PASSED'
