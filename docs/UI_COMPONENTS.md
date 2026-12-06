# Mobile agent chat interface

Status: live local interface at `http://127.0.0.1:8766/mobile.html`, wired to real OMEGA CLI commands.

## Component choice

From the AICSS catalogue I selected the **Approval Card** (free, MIT-licensed) because OMEGA's defining behaviour is governed human approval — it is more relevant than a generic chat bubble or table. The pattern is adapted into plain HTML/CSS/JS with OMEGA's light claymorphism tokens; React/Vue/Svelte source was not used. No Pro component source was accessed or reconstructed.

Supporting patterns in the same view: thinking state, tool-call row, streaming text caret, and a bounded composer. These are OMEGA-authored, not copied from a licensed component.

## Real behaviour

- The approval card asks up to two multiple-choice questions, one at a time, then calls `POST /api/approval?decision=allow|deny`.
- The server runs `omega policy-decide --tool file.write --decision ...` through the real release binary and returns the JSON result, including operation id and authorization state.
- "Send" runs a real `omega agent-demo` task and displays the resulting state, evidence, checkpoints and file content.
- The main local interface at `http://127.0.0.1:8766/` links to the mobile view.

## Verification evidence

```
MOBILE_HTTP=200 BYTES=7657
HAS_APPROVAL=True
APPROVAL_HTTP=200
→ {"authorized":true,"decision":"allow","tool":"file.write", ...}
docs/mobile_preview.png → 38,005 bytes, rendered by headless Chrome at 430x900
```

A bug was found and fixed during this work: the local server initially served the main page for every GET path; `/mobile.html` now returns the mobile file.

## Boundaries

This is a local web presentation over the CLI, not a native mobile app and not an interactive TUI. It contains no credentials and binds only to `127.0.0.1`.
