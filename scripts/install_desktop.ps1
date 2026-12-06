# Installs the native OMEGA desktop shell for the current user.
# Per-user install: no administrator rights, no machine-wide changes.
param(
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA 'OMEGA\Desktop'),
    [switch]$NoShortcuts
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot

$source = Join-Path $root 'dist\OMEGA-desktop'
if (-not (Test-Path -LiteralPath (Join-Path $source 'OMEGA.exe'))) {
    Write-Error "Missing build output. Run: scripts\build_desktop.ps1"
    exit 1
}

# The shell locates the harness through this variable, so an installed copy
# keeps working while the checkout stays where it is.
New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
Copy-Item -Path (Join-Path $source '*') -Destination $InstallDir -Recurse -Force

$exe = Join-Path $InstallDir 'OMEGA.exe'
if (-not (Test-Path -LiteralPath $exe)) { Write-Error 'Install copy failed'; exit 1 }

if (-not $NoShortcuts) {
    $shell = New-Object -ComObject WScript.Shell
    $start = Join-Path ([Environment]::GetFolderPath('Programs')) 'OMEGA.lnk'
    $desktop = Join-Path ([Environment]::GetFolderPath('Desktop')) 'OMEGA.lnk'

    foreach ($link in @($start, $desktop)) {
        $sc = $shell.CreateShortcut($link)
        $sc.TargetPath = $exe
        $sc.WorkingDirectory = $root
        $sc.IconLocation = (Join-Path $InstallDir 'omega.ico')
        $sc.Description = 'OMEGA local harness'
        $sc.Save()
    }
    Write-Output "SHORTCUT_START=$start"
    Write-Output "SHORTCUT_DESKTOP=$desktop"
}

# Record the checkout so the installed shell can start the local service.
[Environment]::SetEnvironmentVariable('OMEGA_HOME', $root, 'User')

Write-Output "INSTALLED_EXE=$exe"
Write-Output "OMEGA_HOME=$root"
Write-Output 'UNINSTALL=remove the shortcut and the OMEGA\Desktop folder under LOCALAPPDATA'
