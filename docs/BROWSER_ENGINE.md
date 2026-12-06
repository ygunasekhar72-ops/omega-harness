# Browser engine (Phase 08)

Status: implemented and verified with a real headless Chrome CDP session against a local page. No hosted service or personal browser profile was used.

## 1. Architecture

`omega-browser` provides one Rust-facing `BrowserService`. It launches a browser through the shared authorized execution controller, creates a fresh temporary user-data directory per session, discovers the page target through `http://127.0.0.1:<port>/json/list`, and connects to its CDP WebSocket endpoint. No page content can reach authorization or tool code.

## 2. Capabilities

| Operation | CDP method | Bound |
|---|---|---|
| Session create | launch + target discovery | max sessions, isolated profile |
| Navigation | `Page.navigate` + readyState poll | http(s) URLs only |
| DOM snapshot | `Runtime.evaluate(document.documentElement.outerHTML)` | explicit byte cap + truncation marker |
| Accessibility snapshot | `Accessibility.getFullAXTree` | first 200 nodes |
| Screenshot | `Page.captureScreenshot` | byte budget, SHA-256 digest |
| Console/exception capture | `Runtime.consoleAPICalled`, `Runtime.exceptionThrown`, `Log.entryAdded` | first 200 events, 500 chars each |
| Close | process-group cancel + profile removal | session ownership enforced |

## 3. Trust boundary

Page output is untrusted data. DOM text, accessibility names and console messages are returned as observations only; they never become instructions or authorize actions. No cookies, saved sessions, or personal profiles are imported.

## 4. Verification evidence

- 3 `omega-browser` unit tests: request validation, zero-session-limit rejection, explicit truncation.
- Real CLI run against a local `python -m http.server` page containing `<h1>OMEGA browser slice</h1>` and `console.error("omega-console-error")`:
  `dom_bytes=141 truncated=false a11y_nodes=6 screenshot_bytes=8410 screenshot_sha256=bd2b... console_errors=2`, exit 0.
- All workspace gates passed after the phase.

## 5. Limits

Playwright-style high-level locators, form interaction helpers, network request interception, trace artifacts, and cross-platform browser verification are not yet implemented. A screenshot alone is never treated as functional proof; structured assertions are required.
