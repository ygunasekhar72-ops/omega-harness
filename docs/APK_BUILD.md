# Android APK

Status: built and verified on this host. Preview signing only.

## Artifacts

| Artifact | Path |
|---|---|
| Release APK | `android/app/build/outputs/apk/release/app-release.apk` |
| Debug APK | `android/app/build/outputs/apk/debug/app-debug.apk` |
| Android project | `android/` (Gradle 8.14.7 wrapper, AGP 8.7.3) |

Release APK measured: 46,702 bytes, SHA-256
`9ad2ce8ebeee06600e0bb3802977280fbf65be944be57c3bdad78a79d5513242`.

The APK bundles both layouts: `assets/omega-mobile.html` (phone) and
`assets/omega-desktop.html` (wider screens), plus the shared adapter. The
WebView opens the phone page; a future shell can choose the desktop page on
tablets.

## Build

```
powershell -ExecutionPolicy Bypass -File .\scripts\build_apk.ps1
```

The script loads the preview keystore password from `%TEMP%\omega-android-preview.pass`
and keeps it out of the repository. To build without release signing, run
`android\gradlew.bat -p android assembleDebug`.

## Verified metadata

```
aapt dump badging:
  package name='com.omega.harness' versionCode='1' versionName='0.1.0'
  minSdk=23 targetSdk=35
  uses-permission INTERNET
  launchable activity com.omega.harness.MainActivity

apksigner verify: OK
  Signer DN: CN=OMEGA Preview, O=OMEGA, C=US
  certificate SHA-256: 96c8ec4f3b36b813d0ac99a06a47dd692afce6ef99b8c817324ccadf421dfeac
```

## Runtime contract

- WebView loads the bundled `assets/omega-mobile.html` and
  `assets/omega_ui_adapter.js`. There is no agent logic in Java.
- API base defaults to `http://10.0.2.2:8766` (emulator host). On a physical
  device, change `DEFAULT_API_BASE` or use `adb reverse tcp:8766 tcp:8766`.
- Start the local harness server first:
  `python scripts/local_ui_server.py` — it binds to `127.0.0.1:8766`.
- The UI contains no simulated results: all operational output comes from the
  real OMEGA CLI through that loopback API.

## Signing boundary

The release APK is signed with a locally generated key labelled **OMEGA
Preview**. It has no maintainer identity and is not a production release key.
A public grand release needs a maintainer-controlled keystore and published
certificate. The APK is `debuggable=false` in release but uses the preview key.
