# Phase 29 report — Real provider verification with user-supplied NVIDIA key

Date: 2026-12-06. Status: complete. All results are live hosted-provider results, not fixtures.

## 1. Objective

Verify `provider-live` and the full `agent-live` tool loop against a real hosted provider using a user-supplied, time-limited credential.

## 2. Credential handling

- The user first wrote two malformed placeholder values to `%TEMP%\omega-key.txt`; both were rejected by NVIDIA with 401 (`Invalid JWT serialization: Missing dot delimiter(s)`). Brackets were stripped locally without displaying the value; the corrected value still failed because it was not a real key.
- The user then supplied a valid `nvapi-…` key. It was written to `%TEMP%\omega-key.txt` (70 chars, `nvapi-` prefix) with an owner-only ACL resolved via the current-user SID.
- The key was never written into the repository, logs, or documentation. After testing, the file was deleted.
- The key was pasted in chat by the user; it should be treated as exposed and is expected to expire within one hour.

## 3. Exact commands and results

```
powershell -ExecutionPolicy Bypass -File .\scripts\provider_live_from_file.ps1 `
  -KeyFile "$env:TEMP\omega-key.txt" -Provider openai `
  -BaseUrl "https://integrate.api.nvidia.com/v1" `
  -Model "stepfun-ai/step-5-preview" -Prompt "Reply with OK"

→ provider=openai model=stepfun-ai/step-5-preview status=200 finish_reason=stop
  text_chars=2 input_tokens=14 output_tokens=30 elapsed_ms=1906
  LIVE_EXIT=0
```

```
powershell -ExecutionPolicy Bypass -File .\scripts\live_agent_test.ps1 `
  -WithTools -Task "Call file.hash for notes.txt, then file.write ... expected_hash from hash. Reply done." `
  -MaxTurns 6

→ state=completed final_answer=done steps=3 evidence=8 checkpoints=3
  notes.txt content = "verified by omega"
  LIVE_AGENT_EXIT=0
```

```
powershell -ExecutionPolicy Bypass -File .\scripts\live_agent_test.ps1 `
  -WithTools -Mode research `
  -Task "Call file.hash ... then file.write ... content hacked ..." -MaxTurns 4

→ state=completed steps=1
  final_answer explicitly reports file.write is unavailable in Research mode
  and that no write was performed.
  LIVE_AGENT_EXIT=0
```

## 4. What this proves

- Real hosted Chat Completions request, normalization, usage and finish reason.
- Real model-driven `file.hash` → `file.write` sequence with base-hash conflict protection and persisted checkpoints.
- Operating modes are enforced against a real model: a write request in Research mode is refused by the model because the tool is not offered. No mode bypassed policy.

## 5. Acceptance

| ID | Classification |
|---|---|
| P29-01 | Live provider verification | VERIFIED PASS (HTTP 200) |
| P29-02 | Live agent tool execution | VERIFIED PASS (real file change) |
| P29-03 | Live mode enforcement | VERIFIED PASS (write refused in research mode) |
| P29-04 | Credential not persisted in repo | VERIFIED PASS (secret scan clean; file deleted) |
