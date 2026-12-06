# Android APK

Status: built and verified on this host. Signed by the maintainer keystore.

## Artifacts

| Artifact | Path |
|---|---|
| Release APK | `android/app/build/outputs/apk/release/app-release.apk` |
| Debug APK | `android/app/build/outputs/apk/debug/app-debug.apk` |
| Android project | `android/` (Gradle 8.14.7 wrapper, AGP 8.7.3) |

Release APK measured: 47,463 bytes, SHA-256
`779cf3ddeaf3e7f76797e509c26fe10d7e46ce0d91aaa6c13b1e833dfece3d8d`
(rebuilt with the maintainer keystore; the earlier 46,702-byte build was
preview-signed).

The APK bundles both layouts: `assets/omega-mobile.html` (phone) and
`assets/omega-desktop.html` (wider screens), plus the shared adapter. The
WebView opens the phone page; a future shell can choose the desktop page on
tablets.

## Build

```
powershell -ExecutionPolicy Bypass -File .\scripts\build_apk.ps1
```

The script signs with the maintainer keystore at
`%LOCALAPPDATA%\OMEGA\signing\android-release.jks` when it exists, and reports
`APK_SIGNING_LEVEL=maintainer`. Otherwise it falls back to the preview keystore
in `%TEMP%` and reports `APK_SIGNING_LEVEL=preview (not a release authority)`.
Neither keystore is ever placed in the repository. To build without release
signing, run `android\gradlew.bat -p android assembleDebug`.

Create the maintainer keystore once:

```
powershell -ExecutionPolicy Bypass -File .\scripts\android_release_key.ps1 -Action Init
powershell -ExecutionPolicy Bypass -File .\scripts\android_release_key.ps1 -Action Status
```

Back the keystore and its password file up somewhere you control. Android
identifies an app by its signing certificate, so losing the keystore means
future APKs cannot upgrade an already-installed OMEGA.

## Verified metadata

```
aapt dump badging:
  package name='com.omega.harness' versionCode='1' versionName='0.1.0'
  minSdk=23 targetSdk=35
  uses-permission INTERNET
  launchable activity com.omega.harness.MainActivity

apksigner verify: OK
  Signer DN: CN=OMEGA Maintainer, O=OMEGA, C=US
  certificate SHA-256: 193789bbafd2bf58e85582fd4619ebd728106c6a37026967b95a26cb3406a0db
  certificate SHA-1:   7c6751c6792a199bc6c7e63c527354d1fa704a59
  signature scheme:    RSA-4096, 10,000-day validity
```

## Signing boundary

The release APK is signed by the maintainer keystore created with
`scripts/android_release_key.ps1`. The certificate subject is `CN=OMEGA
Maintainer`, distinct from the `CN=OMEGA Preview` development certificate, and
`apksigner verify --print-certs` on a distributed APK therefore shows which key
signed it.

What this establishes: the APK came from the holder of that keystore. What it
does not establish: that the build host was uncompromised or that the source was
audited. Publish the certificate SHA-256 above so users can compare it.

The APK is `debuggable=false` in release.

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
