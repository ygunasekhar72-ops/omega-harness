# Builds the release APK with the local preview signing key.
# The keystore and password stay outside the repository.
$ErrorActionPreference = 'Stop'
$pwFile = Join-Path $env:TEMP 'omega-android-preview.pass'
$store = Join-Path $env:TEMP 'omega-android-preview.jks'
$keytool = Join-Path $env:JAVA_HOME 'bin\keytool.exe'

if (-not (Test-Path -LiteralPath $pwFile)) {
    $password = [guid]::NewGuid().ToString('N') + [guid]::NewGuid().ToString('N')
    Set-Content -LiteralPath $pwFile -Value $password -Encoding ASCII
}
$password = (Get-Content -LiteralPath $pwFile -Raw).Trim()
if (-not (Test-Path -LiteralPath $store)) {
    & $keytool -genkeypair -keystore $store -alias omega -keyalg RSA -keysize 2048 `
        -validity 10000 -storepass $password -keypass $password `
        -dname 'CN=OMEGA Preview, O=OMEGA, C=US' | Out-Null
}
$sid = (whoami /user | Select-String 'S-1-5-').Line.Split()[-1]
foreach ($path in @($pwFile, $store)) {
    icacls $path /inheritance:r /grant "*$sid`:(R,W)" | Out-Null
}
$env:OMEGA_SIGN_STORE = $store
$env:OMEGA_SIGN_PASS = $password
& .\android\gradlew.bat -p android --no-daemon assembleRelease
if ($LASTEXITCODE -ne 0) { Write-Error "Gate failed: APK build (exit $LASTEXITCODE)"; exit 1 }
$apk = 'android\app\build\outputs\apk\release\app-release.apk'
& "$env:LOCALAPPDATA\Android\Sdk\build-tools\35.0.0\apksigner.bat" verify $apk
if ($LASTEXITCODE -ne 0) { Write-Error 'Gate failed: APK signature'; exit 1 }
Write-Output "APK_READY=$apk"
