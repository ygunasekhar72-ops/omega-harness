# Phase 25 report — Real end-to-end agent runs and harness improvements

Date: 2026-12-05. Status: complete; real agent loop executed against a hosted provider, including a real authorized file write.

## 1. Objective

Move beyond fixtures: exercise the actual agent state machine, provider gateway, authorization and tool execution against a live OpenAI-compatible endpoint, and fix the defects that the real run exposed.

## 2. Defects found by real testing and fixed

1. **UUID sent as model name.** `CanonicalRequest.model` is a typed UUID; adapters sent `request.model.to_string()` to the provider. Added `model_name: Option<String>` to `CanonicalRequest`, used it in OpenAI and Anthropic adapters, and injected it through `ProviderModelClient::with_model_name`. Regression test added.
2. **Duplicate `content-type` header.** `HttpTransport::post` called `.json()` (which sets `Content-Type`) and then added `content-type` again from the adapter header list. The endpoint rejected the malformed request and the adapter reported `invalid_json`. The transport now skips duplicate `content-type`.
3. **Tools always offered.** The agent sent tool schemas on every turn, so a conservatively declared model was rejected by capability checks before any text response. `ModelClient::supports_tools()` now gates tool-spec inclusion; fixtures still return true.
4. **Hidden diagnostics.** The CLI printed error context only for `serialization.invalid`, hiding the `detail: Code("invalid_json")` that identified defect 2. It now prints all safe context for every error.
5. **Model could not perform a safe write.** `file.write` requires `expected_hash`, but a model cannot compute SHA-256. Added read-only `file.hash`, described the hash→write protocol in tool specs and the system prompt.
6. **Fake tool syntax in text.** With tools unavailable, the model emitted `<tool_call>` text that the harness treated as an answer. The system prompt now explicitly forbids tool-call syntax when no tools are available.

## 3. New CLI surface

```
omega agent-live --workspace <dir> --policy <file> --db <file> \
  --base-url <url> --model <name> --task <text> \
  [--tool-calling-source unknown|user_declared|vendor_documented|measured] \
  [--max-turns <n>]
```

Tool calling is **never inferred**: it is enabled only by an explicit provenance flag. `scripts/live_agent_test.ps1` is the reproducible end-to-end harness; it reads the user-only key file and never prints the key.

## 4. Real run evidence

Hosted endpoint: `https://integrate.api.nvidia.com/v1`, model `stepfun-ai/step-5-preview`, credential from `%TEMP%\omega-key.txt` (user-only ACL).

### Text-only (no capability declared)

```
state=completed final_answer=OK steps=0 evidence=2 checkpoints=0
LIVE_AGENT_EXIT=0
```

### Real tool read (`--tool-calling-source user_declared`)

```
state=completed final_answer="The exact content of notes.txt is: original"
steps=1 evidence=4 checkpoints=1
LIVE_AGENT_EXIT=0
```

### Real tool write (hash → write → verify)

```
state=completed final_answer=done steps=3 evidence=8 checkpoints=3
notes.txt content = "verified by omega"
notes.txt sha256 = e794a1ea0e24bfa7d700b5efb6babb55bcc99041eb1e5d75cb05208eeaab08de
state.db: agent_tasks=1, agent_checkpoints=3, schema_migrations=3
LIVE_AGENT_EXIT=0
```

### Fail-closed negative check

Without `--tool-calling-source`, a tool task produced a plain-text refusal and `steps=0`; no tool was invoked.

## 5. Quality gates

```
cargo fmt --all --check → exit 0
cargo clippy --workspace --all-targets -- -D warnings → exit 0
cargo test --workspace → 156 passed, 0 failed
cargo build --release → Finished
scripts/verify.ps1 → ALL GATES PASSED (exit 0)
```

One transient failure occurred during this phase: the real Docker health-check test failed because Docker Desktop had stopped. Docker Desktop was restarted, `docker version` returned `29.9.3`, and the full suite passed again. No failing component was disabled.

## 6. Acceptance

| ID | Classification |
|---|---|
| P25-01 | Live agent loop through provider gateway — VERIFIED PASS |
| P25-02 | Real authorized tool read — VERIFIED PASS |
| P25-03 | Real conflict-safe tool write — VERIFIED PASS |
| P25-04 | Fail-closed capability enforcement — VERIFIED PASS |
| P25-05 | Persistence of task and checkpoints — VERIFIED PASS |
| P25-06 | Quality gates — VERIFIED PASS |
