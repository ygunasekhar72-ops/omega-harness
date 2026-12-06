# Optional supply-chain checks. Tools are discovered, not assumed.
# Usage: powershell -ExecutionPolicy Bypass -File .\scripts\supply_chain.ps1
$ErrorActionPreference = 'Continue'

$cargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
if (-not (Test-Path $cargo)) { $cargo = 'cargo' }

Write-Host '== lockfile =='
if (Test-Path 'Cargo.lock') { Write-Host 'Cargo.lock present' } else { Write-Error 'Gate failed: Cargo.lock missing'; exit 1 }

Write-Host '== license notices =='
foreach ($path in @('LICENSE', 'THIRD_PARTY_NOTICES.md')) {
    if (-not (Test-Path $path)) { Write-Error "Gate failed: $path missing"; exit 1 }
}
Write-Host 'LICENSE and THIRD_PARTY_NOTICES.md present'

$audit = Get-Command 'cargo-audit' -ErrorAction SilentlyContinue
if ($audit) {
    Write-Host '== cargo audit =='
    & $cargo audit
    if ($LASTEXITCODE -ne 0) { Write-Error "Gate failed: cargo audit (exit $LASTEXITCODE)"; exit 1 }
} else {
    Write-Host 'SKIP cargo audit: tool not installed (not a pass)'
}

$deny = Get-Command 'cargo-deny' -ErrorAction SilentlyContinue
if ($deny) {
    Write-Host '== cargo deny check =='
    & $cargo deny check
    if ($LASTEXITCODE -ne 0) { Write-Error "Gate failed: cargo deny (exit $LASTEXITCODE)"; exit 1 }
} else {
    Write-Host 'SKIP cargo deny: tool not installed (not a pass)'
}

Write-Host 'SUPPLY_CHAIN CHECKS COMPLETE (skips are explicitly not passes)'
