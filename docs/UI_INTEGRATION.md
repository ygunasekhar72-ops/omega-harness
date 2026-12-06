# UI integration — user-supplied interface

Date: 2026-12-08, updated 2026-12-09. Status: integrated, cleaned, packaged
for phone and laptop.

## Source and preservation

- Source: `C:\Users\Y Venkatesulu\Downloads\Mobile Devices\omicron-mobile-v0.3.html`
  (pristine restore point, 66,159 bytes).
- Copied to `docs/omega-mobile.html` (now 58,107 bytes after demo removal).
- Integration change: one `<script src="/omega_ui_adapter.js">` tag before
  `</body>`. The laptop page adds only an inline layout `<style>` block.
- The user owns the UI; the harness owns only the adapter and integration.
  Rename or restyle the page freely — the adapter contract is
  `window.send`, `window.omegaRunCommand`, `window.omegaStopRun` and the
  existing `go`/`content` hooks.

## Adapter boundary

`docs/omega_ui_adapter.js` is a thin boundary. It contains no agent logic.
Every action calls `scripts/local_ui_server.py`, which runs the real release CLI.

Wired actions:

- Chat send → `/api/live-task` when `%TEMP%\omega-key.txt` exists, otherwise
  `/api/task` (deterministic fixture). The reply prefix states which was used.
- Code / Activity / Task / Capabilities / Security / Evolution / Artifacts /
  Providers screens → real CLI data via `/api/repo`, `/api/audit`,
  `/api/evaluate`, `/api/catalogue`, `/api/health`, `/api/proposals`,
  `/api/release`.
- Terminal → real `omega status` output from `/api/status`.
- Approval policy decisions, tool audit and health remain available through
  the existing server endpoints.

Settings toggles and provider profile forms are presentation-only; they do not
write configuration yet and are not presented as if they do.

## Two layouts, one codebase

| Layout | File | Use |
|---|---|---|
| Phone | `docs/omega-mobile.html` | browsers, Android WebView |
| Laptop | `docs/omega-desktop.html` | desktop app window, 900 px and wider |

Details and launcher: `docs/LAPTOP_APP.md`.

## Evidence

```
/omega-mobile.html       → HTTP 200, 58,107 bytes
/omega-desktop.html      → HTTP 200, 59,526 bytes
/omega_ui_adapter.js     → HTTP 200, 4,058 bytes
/api/health              → ok=true
/api/catalogue?q=file    → ok=true, tools=468 skills=347
/api/audit               → ok=true, typed=319 synthetic=10
/api/evaluate            → ok=true, 20/20
/api/task                → ok=true, state=completed, steps=2, evidence=6
/api/live-task           → HTTP 400 when no key file (honest, not faked)

node --check on both pages' inline script → 0
node --check docs/omega_ui_adapter.js     → 0
demo/prototype/sample/simulated markers   → 0 in both UI files

Chrome CDP, desktop page 1360x880:
  adapter=active, stop=true, cmd=true, desktopCss=true
  send() → state=completed steps=2 evidence=6 (deterministic fixture label)
```

Screenshots: `docs/omega_mobile_clean.png` (430x900),
`docs/omega_laptop_preview.png` (1360x880).

## Packaging

- Android: `docs/APK_BUILD.md` — release APK built and signature-verified with
  a local preview key.
- Laptop: `docs/LAPTOP_APP.md` — launcher plus app-style window.

## Not integrated yet

- Live provider chat requires the user to place a current key file locally;
  it falls back to the fixture path and labels it clearly.
- Browser preview remains a mock; real CDP verification is a harness capability
  but is not bound to this UI screen.
- Settings and provider forms do not persist configuration yet.
