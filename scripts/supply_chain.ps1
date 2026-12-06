# Supply-chain checks. Tools are discovered on the real PATH plus the
# cargo bin directory, because a shell that never ran the cargo env script
# cannot see tools that are actually installed.
# Usage: powershell -ExecutionPolicy Bypass -File .\scripts\supply_chain.ps1
$ErrorActionPreference = 'Continue'

$cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
$cargo = Join-Path $cargoBin 'cargo.exe'
if (-not (Test-Path $cargo)) { $cargo = 'cargo' }

# Resolve cargo subcommands by path as well as by PATH lookup. The previous
# version used Get-Command only, which reported cargo-audit and cargo-deny as
# "not installed" even though both were present in %USERPROFILE%\.cargo\bin.
function Resolve-CargoTool {
    param([string]$Name)
    $cmd = Get-Command $Name -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    $exe = Join-Path $cargoBin "$Name.exe"
    if (Test-Path -LiteralPath $exe) { return $exe }
    return $null
}

Write-Host '== lockfile =='
if (Test-Path 'Cargo.lock') { Write-Host 'Cargo.lock present' } else { Write-Error 'Gate failed: Cargo.lock missing'; exit 1 }

Write-Host '== license notices =='
foreach ($path in @('LICENSE', 'THIRD_PARTY_NOTICES.md')) {
    if (-not (Test-Path $path)) { Write-Error "Gate failed: $path missing"; exit 1 }
}
Write-Host 'LICENSE and THIRD_PARTY_NOTICES.md present'

$audit = Resolve-CargoTool 'cargo-audit'
if ($audit) {
    Write-Host "== cargo audit ($audit) =="
    & $audit audit
    if ($LASTEXITCODE -ne 0) { Write-Error "Gate failed: cargo audit (exit $LASTEXITCODE)"; exit 1 }
} else {
    Write-Host 'SKIP cargo audit: tool not installed (not a pass)'
}

$deny = Resolve-CargoTool 'cargo-deny'
if ($deny) {
    Write-Host "== cargo deny ($deny) =="
    & $deny check
    if ($LASTEXITCODE -ne 0) { Write-Error "Gate failed: cargo deny (exit $LASTEXITCODE)"; exit 1 }
} else {
    Write-Host 'SKIP cargo deny: tool not installed (not a pass)'
}

Write-Host 'SUPPLY_CHAIN CHECKS COMPLETE (skips are explicitly not passes)'
