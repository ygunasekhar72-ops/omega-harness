# Laptop interface

Status: built and verified on this host. Same UI, wider layout, one-command start,
and a native desktop window (`OMEGA.exe`) that needs no browser chrome.

## What it is

The laptop build is the same interface as the phone build, served from the same
`docs/omega-mobile.html` content with an added desktop layout layer. There is no
second UI codebase and no duplicated agent logic.

| Piece | Path |
|---|---|
| Desktop page | `docs/omega-desktop.html` |
| Layout layer | inline `<style id="omega-desktop-layout">` in that file |
| Shared adapter | `docs/omega_ui_adapter.js` |
| Local server | `scripts/local_ui_server.py` |
| Launcher | `scripts/launch_laptop.ps1` |
| Double-click entry | `OMEGA-laptop.cmd` |
| Shortcut maker | `scripts/create_shortcut.ps1` |
| Native shell | `desktop/OmegaDesktop/` (WinForms + WebView2) |
| Native build gate | `scripts/build_desktop.ps1` |
| Per-user installer | `scripts/install_desktop.ps1` |
| App icon | `desktop/OmegaDesktop/omega.ico` (`scripts/make_icon.py`) |

## Start it

Double-click `OMEGA-laptop.cmd`, or:

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\launch_laptop.ps1
```

The launcher:

1. verifies `target\release\omega-cli.exe` exists;
2. starts `scripts/local_ui_server.py` if port 8766 is free;
3. waits for the port, then checks the page returns HTTP 200;
4. opens the page in an app-style window (Chrome/Edge `--app`, 1360x880),
   falling back to the default browser.

Useful flags:

```powershell
.\scripts\launch_laptop.ps1 -Status     # report state, open nothing
.\scripts\launch_laptop.ps1 -NoWindow   # start server only
```

Optionally add a desktop shortcut:

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\create_shortcut.ps1
```

## Native desktop app

The browser launcher is the quick path. The packaged app is the polished one: a
single `OMEGA.exe` with its own window, no address bar, no browser profile.

```powershell
.\scripts\build_desktop.ps1          # publish → dist\OMEGA-desktop\OMEGA.exe
.\scripts\install_desktop.ps1        # per-user install, no admin prompt
```

`install_desktop.ps1` copies the published build to
`%LOCALAPPDATA%\OMEGA\Desktop`, creates `OMEGA.lnk` in the Start Menu and on the
Desktop, and sets the user environment variable `OMEGA_HOME` to the checkout so
the installed copy can find `scripts\local_ui_server.py` and
`target\release\omega-cli.exe`.

The shell owns its service:

- if port 8766 is free it starts `python scripts\local_ui_server.py` and records
  the PID;
- on close it kills **only** a server it started;
- if a server is already running (yours, from the launcher), it attaches to it
  and leaves it alive on exit.

If neither the checkout nor `OMEGA_HOME` resolves, the window opens with an
explicit message — `Could not start the local OMEGA service. / Expected: python
scripts\local_ui_server.py in the project root.` — rather than a blank page.

Requirements: .NET 9 desktop runtime (or the SDK) and the WebView2 Runtime, both
already present on Windows 11 and installed by the Edge updater elsewhere.

## Layout

Above 900 px the page becomes a two-column application shell: a 268 px
navigation rail (brand, Code/Artifacts/recents/Activity/Settings, profile and
New chat) beside a reading column capped at 860 px. Below 900 px the original
phone layout applies unchanged. The composer and message column share the same
max width so text does not stretch across a wide monitor.

## Verified behaviour

```
/omega-desktop.html     → HTTP 200, 59,526 bytes
/omega-mobile.html      → HTTP 200, 58,107 bytes
/omega_ui_adapter.js    → HTTP 200, 4,058 bytes
node --check (both pages' inline script) → 0
node --check (adapter)                   → 0
```

Chrome CDP on the desktop page at 1360x880:

```
adapter=active  stop=true  cmd=true  adapterScript=true  desktopCss=true
geometry: drawer x=25 w=268 h=654; New chat button inside drawer-foot
          x=172 y=625 w=107 h=44 — no overlap with the conversation column
send() with draft 'read notes.txt' →
  [deterministic fixture] { "state": "completed", "steps": 2,
                            "evidence": 6, "checkpoints": 2 } FILE=updated by live ui
```

The fixture label is shown because no provider key file is present on this
host. With `%TEMP%\omega-key.txt` present the same button calls
`/api/live-task` instead.

Screenshot: `docs/omega_laptop_preview.png` (48,792 bytes, 1360x880).

## Boundary

- The layout layer is presentation only. It adds no agent logic and no new
  network endpoints.
- The desktop page is a copy of the phone page, so UI edits must be applied to
  `docs/omega-mobile.html` first and then re-copied, or applied to both.
- The bundled Android asset `android/app/src/main/assets/omega-desktop.html`
  is copied from `docs/omega-desktop.html`; keep them in sync.
- The local server binds `127.0.0.1:8766` only. It is not exposed to the
  network, and the laptop build reads no credentials.
