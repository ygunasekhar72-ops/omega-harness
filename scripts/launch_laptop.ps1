# One-command laptop launcher for the OMEGA local interface.
# Starts the loopback harness server if needed, then opens the desktop layout
# in an app-style window (Chrome/Edge --app) with a plain browser fallback.
param(
    [switch]$NoWindow,   # start the server but do not open a browser
    [switch]$Status      # print state and exit without opening a browser
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$port = 8766
$url = "http://127.0.0.1:$port/omega-desktop.html"

$cli = Join-Path $root 'target\release\omega-cli.exe'
if (-not (Test-Path -LiteralPath $cli)) {
    Write-Error 'Release CLI missing: run cargo build --release first'
    exit 1
}

function Test-Port {
    [bool](Get-NetTCPConnection -LocalPort $port -State Listen -ErrorAction SilentlyContinue)
}

if (-not (Test-Port)) {
    $out = Join-Path $env:TEMP 'omega-laptop-server.log'
    $err = Join-Path $env:TEMP 'omega-laptop-server.err.log'
    # Start-Process detaches the server: it holds no handle on this console.
    Start-Process -FilePath 'python' -ArgumentList @('scripts/local_ui_server.py') `
        -WorkingDirectory $root -WindowStyle Hidden `
        -RedirectStandardOutput $out -RedirectStandardError $err | Out-Null
    for ($i = 0; $i -lt 60; $i++) {
        Start-Sleep -Milliseconds 500
        if (Test-Port) { break }
    }
}

if (-not (Test-Port)) {
    Write-Error "Local server did not start. See $env:TEMP\omega-laptop-server.log"
    exit 1
}

$check = Invoke-WebRequest -Uri $url -UseBasicParsing -TimeoutSec 20
if ($check.StatusCode -ne 200) { Write-Error "UI not reachable: $url"; exit 1 }

Write-Output "OMEGA_LAPTOP_READY=$url"
Write-Output "SERVER_PID=$((Get-NetTCPConnection -LocalPort $port -State Listen).OwningProcess)"
Write-Output "API_BASE=http://127.0.0.1:$port"

if ($NoWindow -or $Status) { return }

$appArgs = @(
    "--app=$url", '--window-size=1360,880',
    ('--user-data-dir=' + (Join-Path $env:TEMP 'omega-laptop-profile'))
)
$browser = @(
    'C:\Program Files\Google\Chrome\Application\chrome.exe',
    'C:\Program Files (x86)\Google\Chrome\Application\chrome.exe',
    'C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe',
    'C:\Program Files\Microsoft\Edge\Application\msedge.exe'
) | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1

if ($browser) {
    Start-Process -FilePath $browser -ArgumentList $appArgs
    Write-Output 'WINDOW=app'
} else {
    Start-Process $url
    Write-Output 'WINDOW=default-browser'
}
