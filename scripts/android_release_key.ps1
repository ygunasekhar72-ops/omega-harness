# Creates the maintainer Android release keystore.
#
# Android APKs are signed with a keystore, not the RSA signing key used for the
# manifest, so this is a separate key with a separate lifecycle. It lives
# outside the repository at %LOCALAPPDATA%\OMEGA\signing\android-release.jks
# with a generated password stored alongside it, both ACL-restricted to the
# current user.
#
# The keystore is tied to the app's package identity: losing it means future
# APKs cannot upgrade an installed OMEGA. Back it up somewhere you control.
param(
    [ValidateSet('Init', 'Status', 'Fingerprint')]
    [string]$Action = 'Status',
    [switch]$Force
)

$ErrorActionPreference = 'Stop'
$keyDir = Join-Path $env:LOCALAPPDATA 'OMEGA\signing'
$store = Join-Path $keyDir 'android-release.jks'
$pwFile = Join-Path $keyDir 'android-release.pass'
$alias = 'omega'
$keytool = Join-Path $env:JAVA_HOME 'bin\keytool.exe'
if (-not (Test-Path -LiteralPath $keytool)) {
    $cmd = Get-Command keytool -ErrorAction SilentlyContinue
    if (-not $cmd) { Write-Error 'keytool not found; set JAVA_HOME or put keytool on PATH'; exit 1 }
    $keytool = $cmd.Source
}

function Protect-Path([string]$path) {
    $sid = (whoami /user | Select-String 'S-1-5-').Line.Split()[-1]
    $prev = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        & icacls $path /inheritance:r /grant:r "*$sid`:(R,W)" 2>&1 | Out-Null
        $keep = (whoami).Split('\')[-1]
        foreach ($ace in (Get-Acl $path).Access) {
            if ($ace.IdentityReference -notlike "*$keep") {
                & icacls $path /remove:g "$($ace.IdentityReference)" 2>&1 | Out-Null
            }
        }
    }
    finally { $ErrorActionPreference = $prev }
}

switch ($Action) {
    'Init' {
        if ((Test-Path -LiteralPath $store) -and -not $Force) {
            Write-Error 'A maintainer Android keystore already exists. Use -Force only if you accept that installed APKs can no longer be upgraded.'
            exit 1
        }
        New-Item -ItemType Directory -Force -Path $keyDir | Out-Null
        $password = [guid]::NewGuid().ToString('N') + [guid]::NewGuid().ToString('N')
        [System.IO.File]::WriteAllText($pwFile, $password, [System.Text.ASCIIEncoding]::new())

        # RSA-4096, 10000 days. The DN carries the maintainer identity rather
        # than the placeholder used by the preview keystore.
        #
        # keytool writes progress to stderr; Windows PowerShell 5.1 turns that
        # into an ErrorRecord, so stderr is redirected to a file and only the
        # exit code decides success.
        $errFile = Join-Path $env:TEMP ("omega-keytool-" + [guid]::NewGuid().ToString('N') + ".txt")
        $prev = $ErrorActionPreference
        $ErrorActionPreference = 'Continue'
        try {
            & $keytool -genkeypair -keystore $store -alias $alias -keyalg RSA -keysize 4096 `
                -validity 10000 -storepass $password -keypass $password `
                -dname 'CN=OMEGA Maintainer, O=OMEGA, C=US' 2> $errFile | Out-Null
            $code = $LASTEXITCODE
            $output = if (Test-Path -LiteralPath $errFile) { Get-Content -LiteralPath $errFile -Raw } else { '' }
        }
        finally {
            if (Test-Path -LiteralPath $errFile) { Remove-Item -LiteralPath $errFile -Force -ErrorAction SilentlyContinue }
            $ErrorActionPreference = $prev
        }
        if ($code -ne 0) { Write-Error "keytool failed: $output"; exit 1 }

        Protect-Path $store
        Protect-Path $pwFile
        Write-Output 'ANDROID_MAINTAINER_KEYSTORE_CREATED'
        Write-Output "KEYSTORE=$store"
        Write-Output "PASSWORD_FILE=$pwFile (ACL: current user only)"
        Write-Output "ALIAS=$alias"
        Write-Output 'BACK_UP the keystore: without it, installed APKs cannot be upgraded.'
    }

    'Status' {
        if (-not (Test-Path -LiteralPath $store)) {
            Write-Output 'ANDROID_KEYSTORE=absent'
            Write-Output "EXPECTED=$store"
            Write-Output 'Run -Action Init to create the maintainer keystore.'
            exit 0
        }
        $password = (Get-Content -LiteralPath $pwFile -Raw).Trim()
        Write-Output 'ANDROID_KEYSTORE=present'
        Write-Output "KEYSTORE=$store"
        & $keytool -list -keystore $store -storepass $password -alias $alias 2>&1 |
            Select-String -Pattern 'Alias|Entry type|Certificate fingerprint|Owner|Valid' |
            ForEach-Object { Write-Output $_.Line.Trim() }
        Write-Output "ACL_STORE_ENTRIES=$(@((Get-Acl $store).Access).Count)"
        Write-Output "ACL_PASS_ENTRIES=$(@((Get-Acl $pwFile).Access).Count)"
    }

    'Fingerprint' {
        if (-not (Test-Path -LiteralPath $store)) { Write-Error 'keystore missing; run -Action Init'; exit 1 }
        $password = (Get-Content -LiteralPath $pwFile -Raw).Trim()
        & $keytool -list -v -keystore $store -storepass $password -alias $alias 2>&1 |
            Select-String -Pattern 'SHA256:|SHA1:|MD5:' | ForEach-Object { Write-Output $_.Line.Trim() }
    }
}
