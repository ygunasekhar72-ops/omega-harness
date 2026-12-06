# Phase 24 report — Live provider verification

Date: 2026-12-04. Status: complete; real hosted-provider call succeeded through the harness CLI.

## 1. Objective

Close the largest honesty gap from the Phase 23 review: the agent/provider stack had only been exercised with loopback fixtures. Verify a real hosted endpoint using the user's existing local credential.

## 2. Credential handling

The credential was **not** pasted into chat in this phase and was never printed. It was read directly from the local OpenCode credential store (`~/.local/share/opencode/opencode.db`, `credential` table) into a caller-supplied file outside the repository, with access restricted to the current user:

```
icacls <file> /inheritance:r /grant "<user>:(R,W)"
→ BRIVIX-ak\Y Venkatesulu:(R,W)
```

`scripts/provider_live_from_file.ps1` reads that file into `OMEGA_PROVIDER_KEY`, invokes the real CLI, and clears the variable in a `finally` block. The CLI itself reads the key from the environment only and emits no credential in stdout, errors, or logs. Only a SHA-256 prefix (`555725f42f67`) was displayed to confirm identity.

## 3. Exact command

```
powershell -ExecutionPolicy Bypass -File .\scripts\provider_live_from_file.ps1 `
  -KeyFile "$env:TEMP\omega-key.txt" `
  -Provider openai `
  -BaseUrl "https://integrate.api.nvidia.com/v1" `
  -Model "stepfun-ai/step-5-preview" `
  -Prompt "Reply with OK"
```

## 4. Result

```
provider=openai model=stepfun-ai/step-5-preview status=200 finish_reason=stop
text_chars=2 input_tokens=14 output_tokens=23 elapsed_ms=2511

LIVE_EXIT=0
```

This is a real HTTP call to a hosted OpenAI-compatible endpoint, normalized by OMEGA's provider gateway. It proves credential loading, request construction, transport, response normalization, usage extraction and finish-reason reporting against a live service.

## 5. Notes

- An earlier session logged `getaddrinfo ENOTFOUND integrate.api.nvidia.com`; in this phase `GET /v1/models` returned HTTP 200, so that failure was transient DNS/network, not a code defect.
- The key file remains at `%TEMP%\omega-key.txt` with user-only ACL. Delete with `Remove-Item "$env:TEMP\omega-key.txt"` when no longer needed.
- The older key exposed in chat history has **not** been rotated by the user; this report does not claim that risk is closed.

## 6. Acceptance

| ID | Classification |
|---|---|
| P24-01 | Live hosted-provider call — VERIFIED PASS (HTTP 200) |
| P24-02 | Credential never printed or stored in repo — VERIFIED PASS |
| P24-03 | Response normalization and usage — VERIFIED PASS |
| P24-04 | Key rotation of earlier chat-exposed key — NOT DONE (user decision) |
