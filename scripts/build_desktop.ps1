# Builds and publishes the native OMEGA desktop shell (WebView2).
param(
    [string]$Output = 'dist\OMEGA-desktop'
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$project = Join-Path $root 'desktop\OmegaDesktop\OmegaDesktop.csproj'

if (-not (Test-Path -LiteralPath $project)) { Write-Error "Missing $project"; exit 1 }

& dotnet publish $project -c Release -r win-x64 --self-contained false -o (Join-Path $root $Output)
if ($LASTEXITCODE -ne 0) { Write-Error "Gate failed: desktop publish (exit $LASTEXITCODE)"; exit 1 }

$exe = Join-Path $root (Join-Path $Output 'OMEGA.exe')
if (-not (Test-Path -LiteralPath $exe)) { Write-Error 'Gate failed: OMEGA.exe missing'; exit 1 }

$size = (Get-Item -LiteralPath $exe).Length
$hash = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash.ToLowerInvariant()
Write-Output "DESKTOP_EXE=$exe"
Write-Output "DESKTOP_EXE_BYTES=$size"
Write-Output "DESKTOP_EXE_SHA256=$hash"
