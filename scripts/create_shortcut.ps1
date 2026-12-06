# Creates a Start Menu / Desktop shortcut for the OMEGA laptop interface.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$target = Join-Path $root 'OMEGA-laptop.cmd'
if (-not (Test-Path -LiteralPath $target)) { Write-Error "Missing $target"; exit 1 }

$shell = New-Object -ComObject WScript.Shell
$desktop = [Environment]::GetFolderPath('Desktop')
$path = Join-Path $desktop 'OMEGA.lnk'
$shortcut = $shell.CreateShortcut($path)
$shortcut.TargetPath = $target
$shortcut.WorkingDirectory = $root
$shortcut.IconLocation = "$env:SystemRoot\System32\shell32.dll,13"
$shortcut.Description = 'OMEGA local harness interface'
$shortcut.Save()

if (Test-Path -LiteralPath $path) {
    Write-Output "SHORTCUT_CREATED=$path"
} else {
    Write-Error 'Shortcut was not created'
    exit 1
}
