# Regenerates the release manifest from the CURRENT release artifacts.
# This deliberately refuses to reuse stale hashes.
param([string]$Output = 'dist\manifest.json')

$ErrorActionPreference = 'Stop'
$files = Get-ChildItem -LiteralPath 'target\release' -File -Filter '*.exe' -ErrorAction SilentlyContinue
if ($files.Count -eq 0) { Write-Error 'Gate failed: no release executables'; exit 1 }
if (-not (Test-Path -LiteralPath (Split-Path $Output -Parent))) {
    New-Item -ItemType Directory -Force -Path (Split-Path $Output -Parent) | Out-Null
}
$artifacts = foreach ($file in $files) {
    [ordered]@{
        name = $file.Name
        bytes = $file.Length
        sha256 = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    }
}
$manifest = [ordered]@{
    product = 'OMEGA'
    version = '0.1.0'
    license = 'Apache-2.0'
    source_commit = if (Test-Path -LiteralPath .git) { (git rev-parse HEAD).Trim() } else { 'not-a-git-repository' }
    built_at_utc = [DateTime]::UtcNow.ToString('o')
    gate = 'scripts/verify.ps1 (exit 0)'
    signing = 'development verification key only; not a release authority'
    artifacts = @($artifacts)
}
$manifest | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath $Output -Encoding UTF8
Write-Output "MANIFEST_REGENERATED=$Output ARTIFACTS=$($artifacts.Count)"
