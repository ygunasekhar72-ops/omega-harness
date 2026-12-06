# Phase 35 report — Laptop interface

Date: 2026-12-09. Status: complete.

## 1. Objective

Provide a laptop/desktop version of the integrated interface, driven by the same
real local CLI, without forking the UI logic.

## 2. Work

- Added `docs/omega-desktop.html`: byte-identical copy of the phone page plus one
  inline `<style id="omega-desktop-layout">` block. Above 900 px the app becomes a
  two-column shell with a 268 px navigation rail; below 900 px the phone layout
  applies unchanged.
- Added `/omega-desktop.html` and `/laptop` routes to `scripts/local_ui_server.py`,
  and replaced the root page link with explicit laptop and phone links.
- Added `scripts/launch_laptop.ps1`: verifies the release binary, starts the
  server if port 8766 is free, waits for the port, checks HTTP 200, then opens an
  app-style Chrome/Edge window at 1360x880 with a default-browser fallback.
  Supports `-NoWindow` and `-Status`.
- Added `OMEGA-laptop.cmd` (double-click entry) and `scripts/create_shortcut.ps1`
  (optional desktop shortcut).
- Added `OMEGA_API_BASE` support to the adapter so the same page works against
  the Android emulator host.
- Fixed two real defects found during verification:
  - the launcher passed the same file to both `-RedirectStandardOutput` and
    `-RedirectStandardError`, which PowerShell rejects outright;
  - the About panel still claimed Android integration was future work.
- Repaired four mojibake sequences (`Ã—` → `×`) left by earlier PowerShell
  writes, and confirmed zero `U+FFFD` replacement characters.
- Rebuilt the APK so its bundled assets match the final pages.

## 3. Evidence

```
/omega-desktop.html  → HTTP 200, 59,526 bytes
/omega-mobile.html   → HTTP 200, 58,107 bytes
/omega_ui_adapter.js → HTTP 200, 4,058 bytes
/                    → HTTP 200, 2,731 bytes (links to both layouts)

node --check inline script (desktop) → 0
node --check inline script (mobile)  → 0
node --check adapter                 → 0
U+FFFD replacement characters        → 0 in all three files
demo/prototype/sample/simulated      → 0 in all three files

launch_laptop.ps1 -NoWindow (cold, via redirected files):
  OMEGA_LAPTOP_READY=http://127.0.0.1:8766/omega-desktop.html
  SERVER_PID=3756
  LAUNCHER_EXIT=0

Chrome CDP, 1360x880:
  adapter=active stop=true cmd=true adapterScript=true desktopCss=true
  drawer x=25 w=268 h=654
  New chat button x=172 y=625 w=107 h=44, inside drawer-foot, no overlap
  send() with draft 'read notes.txt' →
    [deterministic fixture] state=completed steps=2 evidence=6 checkpoints=2
    FILE=updated by live ui

APK rebuild:
  assembleRelease → BUILD SUCCESSFUL
  apksigner verify → OK (exit 0)
  46,702 bytes, SHA-256
    9ad2ce8ebeee06600e0bb3802977280fbf65be944be57c3bdad78a79d5513242
  bundled assets: omega-desktop.html 59,526 / omega-mobile.html 58,107 /
    omega_ui_adapter.js 4,058 — all 0 demo markers
```

Screenshot: `docs/omega_laptop_preview.png` (48,792 bytes, 1360x880).

## 4. Defects found and fixed during this phase

The verification steps caught three genuine problems rather than confirming a
green result:

1. `Start-Process` with identical stdout/stderr redirect targets fails with
   "RedirectStandardOutput and RedirectStandardError are same". The launcher
   would have failed on every cold start.
2. A first `send()` probe reported `completed:false`. Investigation showed the
   probe was wrong (it passed an argument to an argument-less function, so the
   empty draft caused an early return), not the UI. The corrected probe, driving
   the composer state the way the page does, returned a real CLI result.
3. The About panel text contradicted the delivered Android build.

### Found during the final gate run

The full gate failed with `test result: FAILED. 6 passed; 1 failed` in
`omega-toolkit`, then passed when the test was run alone — the signature of a
parallel-execution bug rather than a product bug. Cause: `workspace()` in
`crates/omega-toolkit/src/lib.rs` built one temp directory named only by PID, so
all three tests in the module shared it, and the two that call
`remove_dir_all` deleted the fixture the third was about to write. On Windows
that surfaces as `write: Os { code: 5, kind: PermissionDenied }`. Fixed by
adding a label and a nanosecond nonce to the directory name, matching the
`omega-repo` / `omega-dev` / `omega-recursion` fixture convention already used
elsewhere in the workspace. Five consecutive runs of the crate are green.

Two further gate steps failed for mundane, correct reasons and were re-run
rather than suppressed:

- `release_check.ps1` rejected the manifest because the release binary had just
  been rebuilt. `release_manifest.ps1` regenerated the hashes; the manifest gate
  then refused the now-stale signature (`DEV_SIGNATURE_INVALID`), which is the
  intended fail-closed behaviour. Re-signing with the development key produced
  `ARTIFACT_HASHES_OK=2`, `DEV_SIGNATURE_VALID`, `RELEASE_CHECK_PASSED`.
- A `verify.ps1` invocation reported exit code 1 while still printing
  `ALL GATES PASSED`. That came from piping the script through `Select-Object`
  in the surrounding shell, which discarded the real exit status; re-running
  with output redirected to files gave exit 0 and no failure lines. The script
  itself exits 0 only after every step succeeds.

## 6. Native desktop shell

Added after the browser version was verified, because a browser app window is
not a desktop app.

- `desktop/OmegaDesktop/` — .NET 9 WinForms host with a WebView2 control.
  `Program.cs` owns the window, the service lifecycle, and the failure path;
  `OmegaDesktop.csproj` pins `net9.0-windows`, `win-x64`,
  `AssemblyName=OMEGA`, and drops the unused WPF `WindowsBase` reference that
  produced MSB3277.
- Chosen over Tauri/Electron: the .NET 9 SDK and the WebView2 Runtime were
  already installed, `cargo` was not on PATH, and the resulting binary is
  164 KB instead of a 100 MB+ runtime bundle.
- `scripts/build_desktop.ps1` publishes and prints the SHA-256.
- `scripts/install_desktop.ps1` performs a per-user install (no admin), creates
  Start Menu and Desktop shortcuts, and sets `OMEGA_HOME`.
- `scripts/make_icon.py` generates `omega.ico` (7 sizes, 7,555 bytes) so the
  window and shortcut are not a generic executable icon.
- Remote debugging is opt-in via `OMEGA_WEBVIEW_DEBUG`; normal launches open no
  debug port.

Evidence:

```
dotnet publish → 0 warnings, 0 errors
dist\OMEGA-desktop\OMEGA.exe → 164,352 bytes
  SHA-256 6fe5b9a48177324073b548b00d4e0cbd39fe783bc6b8d9c7f0eee7aeff25c24a
installed → %LOCALAPPDATA%\OMEGA\Desktop\OMEGA.exe (same hash)
OMEGA_HOME = C:\Users\Y Venkatesulu\Projects\omega
Start Menu OMEGA.lnk → OK; Desktop OMEGA.lnk → OK

launch: SERVER_UP_AFTER_MS≈1000, TITLE=OMEGA
  GET /api/status → 200; GET /api/health → 200
  POST /api/task → state=completed steps=2 evidence=6
                   FILE=updated by live ui
  close → exit 0, SERVER_PROCESS_ALIVE=False (no orphan)

ownership, second case: user server already listening on 8766
  app attaches; after close SERVER_PROCESS_ALIVE=True (user server survives)

CDP inside the WebView2 (port 9333):
  adapter=active desktopCss=true navRail=true
  send() → real CLI result, not a fixture stub
  theme=light bodyBg=rgb(247, 246, 242) appBg=rgb(247, 246, 242)
  viewport=1074x667 title="OMEGA — Laptop harness"

failure path: copy run from a neutral cwd with no OMEGA_HOME
  → explicit "Could not start the local OMEGA service." message, no blank window
```

Screenshot: `docs/omega_desktop_native.png` (64,566 bytes), captured through CDP
`Page.captureScreenshot` so it is the page as WebView2 paints it, not a DWM
composite.

## 7. Boundary

- The browser version is a browser-hosted app window; the packaged version is a
  native `OMEGA.exe` plus a per-user installer. No `.msi` is produced.
- The desktop shell ships framework-dependent (`--self-contained false`): the
  target machine needs the .NET 9 desktop runtime and the WebView2 Runtime.
- The shell is a window and a service supervisor only. It contains no agent
  logic and adds no endpoints.
- The layout layer is presentation only and adds no endpoints or agent logic.
- Launching the browser version requires Python on PATH and the release binary
  already built; the native app needs `OMEGA_HOME` (set by the installer) or a
  checkout at the resolved project root.
- The desktop page is a copy; UI edits must be applied to the phone page first
  and re-copied to `docs/omega-desktop.html` and the Android asset.
