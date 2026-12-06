# Reproducible OMEGA release packaging (user-controlled, not agent-triggered).
# Usage: powershell -ExecutionPolicy Bypass -File .\scripts\release.ps1
$ErrorActionPreference = 'Stop'

& powershell -ExecutionPolicy Bypass -File .\scripts\verify.ps1
if ($LASTEXITCODE -ne 0) { throw "Quality gates failed; release aborted." }

$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"
& cargo build --release
if ($LASTEXITCODE -ne 0) { throw "Release build failed." }

$dist = Join-Path (Get-Location) 'dist'
New-Item -ItemType Directory -Force -Path $dist | Out-Null

# SBOM before the manifest, so one signature covers the SBOM too.
# SOURCE_DATE_EPOCH is set from the commit time when available, which makes the
# SBOM reproducible instead of embedding "now".
$epoch = $null
if (Test-Path -LiteralPath .git) {
    $epoch = (& git log -1 --format=%ct 2>$null)
    if ($LASTEXITCODE -eq 0 -and $epoch) { $env:SOURCE_DATE_EPOCH = "$epoch".Trim() }
}
& python (Join-Path (Get-Location) 'scripts\generate_sbom.py') --output (Join-Path $dist 'sbom.cdx.json')
if ($LASTEXITCODE -ne 0) { throw "SBOM generation failed." }
Remove-Item Env:\SOURCE_DATE_EPOCH -ErrorAction SilentlyContinue

$files = @()
Get-ChildItem -Path (Join-Path (Get-Location) 'target\release') -Filter '*.exe' | ForEach-Object {
    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $_.FullName).Hash.ToLowerInvariant()
    $files += [ordered]@{ name = $_.Name; bytes = $_.Length; sha256 = $hash }
}

# One manifest writer only. This script used to build its own manifest with a
# hard-coded source_commit, which silently produced a wrong commit id; it now
# delegates so the manifest and the signing path cannot drift apart.
& powershell -ExecutionPolicy Bypass -File (Join-Path (Get-Location) 'scripts\release_manifest.ps1') -Output (Join-Path $dist 'manifest.json')
if ($LASTEXITCODE -ne 0) { throw "Manifest generation failed." }

Write-Host "Release manifest written: $dist\manifest.json"
Write-Host "Executables: $($files.Count)"
Write-Host "Next: sign with scripts\maintainer_signing.ps1 -Action Sign"
