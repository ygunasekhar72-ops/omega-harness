# OMEGA threat model

Status: Phase 00. This is a design-time model; none of the mitigations below are claimed as implemented.

## 1. Assets to protect

1. User source code and private conversation content.
2. Provider credentials and OS credential references.
3. Trusted policy, approval state, and audit integrity.
4. Release signing authority and the active installation.
5. Resource budgets and process isolation configuration.
6. Project isolation (memory/data must not leak between projects).

## 2. Adversaries and entry points

| Actor | Entry point | Capability |
|---|---|---|
| Malicious repository | Files, config, scripts, AGENTS.md-style instructions | Prompt injection, malicious build scripts, path traversal |
| Untrusted model output | Provider response stream | Hallucinated tool calls, privilege-seeking text, malformed tool arguments |
| Malicious MCP server | Tool descriptions, schemas, results | Tool-description injection, schema abuse, excessive permissions |
| Malicious plugin | Manifest, WASM/subprocess payload | Permission self-grant, credential access, resource exhaustion |
| Malicious web page | Browser DOM, console, network | Privileged-command injection via page content, cookie/session theft |
| Malicious dependency | Build scripts, proc macros | Code execution at build time, supply-chain compromise |
| Compromised provider response | Streaming events | Fragment abuse, fake completion, credential exfiltration via URLs |
| Local user error | Approval dialog, config | Stale approval replay, mis-scoped permission, unsafe rollback |

## 3. Threat -> mitigation map

| ID | Threat | Mitigation (design) | Fail-closed behaviour |
|---|---|---|---|
| T01 | Repository instruction overrides policy | Provenance-tagged context; policy only from trusted config | Untrusted source cannot produce permission decisions |
| T02 | Hallucinated privileged tool call | Structured tool-call schema validation; tool ids are enums, not free strings | Unknown tool id rejected |
| T03 | Path traversal / symlink escape | Workspace-relative paths, canonicalization, symlink/junction checks, explicit external-fs scope | Access outside scope denied |
| T04 | Credential disclosure to model/logs | OS credential store references; redaction; error messages carry no secrets | Missing credential -> typed auth diagnostic, no raw key |
| T05 | MCP description injection | Treat descriptions as data; validated schemas; per-server permissions; consent | Unapproved server not started |
| T06 | Plugin self-elevation | Manifest permissions are a *request*, granted by trusted policy; output validated | Unknown permission denied |
| T07 | Browser-to-harness command injection | No page-accessible command channel; isolated temp profile | Page content cannot reach authorization API |
| T08 | Replayed/stale approval | Request digest + scope + policy version + expiry; one-shot consumption | Mismatch -> RequireApproval again |
| T09 | Agent approves its own release | Approval and release APIs absent from agent tool set | Agent call to trusted API is a type error / denied |
| T10 | Candidate overwrites active install | Separate candidate workspace; install only through user-controlled release gate | Write to install path denied |
| T11 | Resource exhaustion | Hierarchical budgets; bounded channels/spawns; output caps | Hard limit -> cancel or reject |
| T12 | Malicious build script / proc macro | Dependency review, cargo-deny, SBOM, build-script audit | Unreviewed dependency not added |
| T13 | Corrupted persistent state | Versioned migrations, transactions, foreign keys, recovery metadata | Failed migration -> refuse start, offer recovery |
| T14 | Unsafe update | Artifact hashes, signed release metadata, rollback danger check | Invalid signature/pinned digest -> reject install |
| T15 | Cross-project memory leak | Project-scoped memory with authorization on retrieval | Cross-project query denied |
| T16 | Incomplete isolation on a platform | Platform capability detection | Unsupported guarantee -> operation rejected, no silent downgrade |
| T17 | Unauthorized subprocess or terminal launch | Default-deny policy with exact canonical executable grants; permits bound to request digests; subagent/plugin origins always denied | Missing/modified grant -> `auth.denied`, no process created |
| T18 | Terminal escape sequences influence privileged UI | Raw-byte scrollback, no escape interpretation in harness, policy code never consumes terminal output | Control sequences remain inert data |
| T19 | Provider credential disclosed to logs/model | Opaque `CredentialRef`, redacting stores, secrets only in HTTP headers, error messages contain no secret values | Missing credential -> typed `credential.missing` |
| T20 | Capability guessed or spoofed by model output | Assertions carry provenance; unknowns are conservative; gateway checks capabilities before network calls | Unsupported/undeclared -> `capability.unsupported`, no request sent |
| T21 | Silent provider switching changes privacy/cost | Explicit route, configured default, or sole adapter only | Ambiguous routing -> `provider.routing_denied` |
| T22 | Malformed tool call from provider executed | Tool name/arguments are data; malformed JSON preserved as string; no execution path in provider crate | Caller must validate before any authorization/execution |
| T23 | Web page issues privileged harness command | Browser crate has no authorization or tool dependency; page observations are raw data; isolated temporary profile | Control sequences and scripts remain inert observations |
| T24 | Plugin manifest self-grants permission | Manifest requests are never grants; activation requires explicit subset; revoked/quarantined are final | Grant outside request -> `plugin.grant_exceeds_request` |
| T25 | MCP tool description injects instructions | Descriptions/schemas are data; tool calls require `McpToolCall` permit; servers disabled by default | Hostile description did not alter policy in test |

## 4. Isolation honesty

- Process groups and Windows Job Objects provide **lifecycle** control, not a complete security sandbox. Microsoft documents that job security limits must be set per process since Windows Vista and that breakaway limits can exclude children (research R9).
- `proot` is not a hardened kernel sandbox.
- An in-process Rust module boundary is not an adversarial boundary against a compromised agent process. The Phase 02 permit type is unconstructable through the public API of other crates, but a compromised process with arbitrary memory access is not contained.
- ConPTY closing terminates the attached client tree (research R8); this is lifecycle behaviour, not isolation.
- Until a separate supervisor process with OS-enforced access control exists, the strongest claim is: **untrusted input is validated before it reaches trusted code**. Do not claim containment of a compromised agent.
- Phase 02 subprocess and terminal execution are enabled **only** by explicit user-authored executable grants. No sandbox claim is made for those executions.

## 5. Residual risks (open)

1. No supervisor process yet -> B1/B6 rely on in-process discipline.
2. No OS credential storage implementation yet -> credentials must not be stored in phase 01 config.
3. No sandbox implementation yet -> granted executions have the user's normal OS privileges; only lifecycle and output budgets are enforced.
4. Prompt injection through tool output cannot be fully eliminated; only mitigated by provenance and privilege separation.
5. Process-tree termination verified on Windows ConPTY/job objects only; Linux/macOS semantics remain unverified.
6. Execution records are in-memory; a crash loses the audit trail for the current session.
7. Phase 03 uses environment-variable credential references, not OS credential storage; secrets reside in process memory while a request runs.
8. Provider HTTP redirect handling and TLS certificate-store behaviour are not yet reviewed per platform.
9. Provider responses are untrusted instructions; only the future agent runtime can decide what to do with them, and it must route all actions through authorization.

## 6. Negative-test obligations

Security acceptance tests are mandatory before calling any of the above "verified". Required negative tests are enumerated in directive section 48 and tracked in [ACCEPTANCE_MATRIX.md](ACCEPTANCE_MATRIX.md). A passing negative test is evidence for that specific test only, not proof of complete security.
