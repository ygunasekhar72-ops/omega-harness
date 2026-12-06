# Builds the release APK.
#
# Signing key selection, strongest first:
#   1. maintainer keystore  %LOCALAPPDATA%\OMEGA\signing\android-release.jks
#      (created by scripts/android_release_key.ps1 -Action Init)
#   2. local preview keystore in %TEMP%, for pipeline testing only
#
# The keystore and password never enter the repository. When the maintainer
# keystore is used the build reports it explicitly, so a preview-signed APK can
# never be mistaken for a release APK.
$ErrorActionPreference = 'Stop'

$maintainerStore = Join-Path $env:LOCALAPPDATA 'OMEGA\signing\android-release.jks'
$maintainerPass = Join-Path $env:LOCALAPPDATA 'OMEGA\signing\android-release.pass'

if ((Test-Path -LiteralPath $maintainerStore) -and (Test-Path -LiteralPath $maintainerPass)) {
    $store = $maintainerStore
    $password = (Get-Content -LiteralPath $maintainerPass -Raw).Trim()
    $signingLevel = 'maintainer'
}
else {
    $pwFile = Join-Path $env:TEMP 'omega-android-preview.pass'
    $store = Join-Path $env:TEMP 'omega-android-preview.jks'
    $keytoolPath = Join-Path $env:JAVA_HOME 'bin\keytool.exe'

    if (-not (Test-Path -LiteralPath $pwFile)) {
        $pass = [guid]::NewGuid().ToString('N') + [guid]::NewGuid().ToString('N')
        Set-Content -LiteralPath $pwFile -Value $pass -Encoding ASCII
    }
    $password = (Get-Content -LiteralPath $pwFile -Raw).Trim()
    if (-not (Test-Path -LiteralPath $store)) {
        & $keytoolPath -genkeypair -keystore $store -alias omega -keyalg RSA -keysize 2048 `
            -validity 10000 -storepass $password -keypass $password `
            -dname 'CN=OMEGA Preview, O=OMEGA, C=US' | Out-Null
    }
    $sid = (whoami /user | Select-String 'S-1-5-').Line.Split()[-1]
    foreach ($path in @($pwFile, $store)) {
        icacls $path /inheritance:r /grant "*$sid`:(R,W)" | Out-Null
    }
    $signingLevel = 'preview (not a release authority)'
}

$env:OMEGA_SIGN_STORE = $store
$env:OMEGA_SIGN_PASS = $password
& .\android\gradlew.bat -p android --no-daemon assembleRelease
if ($LASTEXITCODE -ne 0) { Write-Error "Gate failed: APK build (exit $LASTEXITCODE)"; exit 1 }
$apk = 'android\app\build\outputs\apk\release\app-release.apk'
& "$env:LOCALAPPDATA\Android\Sdk\build-tools\35.0.0\apksigner.bat" verify $apk
if ($LASTEXITCODE -ne 0) { Write-Error 'Gate failed: APK signature'; exit 1 }
Write-Output "APK_SIGNING_LEVEL=$signingLevel"
Write-Output "APK_READY=$apk"
