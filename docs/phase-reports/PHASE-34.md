# Phase 34 report — Clean UI and Android APK

Date: 2026-12-09. Status: complete.

## 1. Objective

Remove simulated/demo content from the integrated mobile UI and prepare an APK.

## 2. Work

- Cleaned `docs/omega-mobile.html`: branding is OMEGA, all visible demo,
  prototype, sample, simulated and illustrative text removed; simulation-only
  functions (`runHTML`, `codeCard`, `diffCard`, `refreshDemoRun`,
  `finishDemoRun`, `copyDemoCode`, `runDemo`) removed; demo constants removed.
- Adapter renamed overrides (`omegaStopRun`, `omegaRunCommand`) and gained
  `OMEGA_API_BASE` support for Android.
- Both JavaScript files pass `node --check`.
- Created `android/` Gradle project (AGP 8.7.3, Gradle 8.14.7 wrapper, SDK 35,
  minSdk 23) with a WebView shell and no Java agent logic.
- Bundled cleaned HTML + adapter as assets.
- Added `scripts/build_apk.ps1`; preview keystore/password remain in `%TEMP%`
  with user-only ACL, never in the repo.

## 3. Evidence

```
node --check docs/omega-mobile.html inline script → 0
node --check docs/omega_ui_adapter.js            → 0
DEMO_MARKERS in both UI files                     → 0
Chrome headless screenshot docs/omega_mobile_clean.png → 25,921 bytes

gradlew assembleRelease → BUILD SUCCESSFUL
aapt dump badging:
  com.omega.harness v0.1.0, minSdk=23, targetSdk=35, INTERNET
apksigner verify → OK, signer CN=OMEGA Preview
APK 28,662 bytes, SHA-256
  15c50508dbd0d8f2fdef213b7931f16f5311850ba511799fbd290c1cb2b374af
```

## 4. Boundary

The APK uses a locally generated preview signing key with no maintainer
identity; production release signing is still blocked on the maintainer's key.
The WebView uses the emulator API base `http://10.0.2.2:8766` and requires the
local harness server to be running.
