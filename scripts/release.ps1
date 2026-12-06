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

$files = @()
Get-ChildItem -Path (Join-Path (Get-Location) 'target\release') -Filter '*.exe' | ForEach-Object {
    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $_.FullName).Hash.ToLowerInvariant()
    $files += [ordered]@{ name = $_.Name; bytes = $_.Length; sha256 = $hash }
}

$manifest = [ordered]@{
    product = 'OMEGA'
    version = '0.1.0'
    license = 'Apache-2.0'
    source_commit = 'not-a-git-repository'
    built_at_utc = (Get-Date).ToUniversalTime().ToString('o')
    gate = 'scripts/verify.ps1 (exit 0)'
    artifacts = $files
}
$manifest | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath (Join-Path $dist 'manifest.json')

Write-Host "Release manifest written: $dist\manifest.json"
Write-Host "Artifacts: $($files.Count)"
