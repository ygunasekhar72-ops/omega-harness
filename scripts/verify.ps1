# Reproducible OMEGA quality gates.
# Usage: powershell -ExecutionPolicy Bypass -File .\scripts\verify.ps1
$ErrorActionPreference = 'Continue'

$cargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
if (-not (Test-Path $cargo)) { $cargo = 'cargo' }

$steps = @(
    @('fmt check', @('fmt', '--all', '--check')),
    @('workspace check', @('check', '--workspace', '--all-targets')),
    @('workspace tests', @('test', '--workspace')),
    @('clippy', @('clippy', '--workspace', '--all-targets', '--', '-D', 'warnings')),
    @('release build', @('build', '--release'))
)

foreach ($step in $steps) {
    $label = $step[0]
    $args = @($step[1])
    Write-Host "== $label =="
    & $cargo @args
    if ($LASTEXITCODE -ne 0) {
        Write-Error "Gate failed: $label (exit $LASTEXITCODE)"
        exit 1
    }
}

Write-Host '== supply chain =='
& powershell -ExecutionPolicy Bypass -File .\scripts\supply_chain.ps1
if ($LASTEXITCODE -ne 0) {
    Write-Error "Gate failed: supply chain (exit $LASTEXITCODE)"
    exit 1
}

Write-Host 'ALL GATES PASSED'
exit 0
