# ADR-0005: Canonical gateway with evidenced capabilities

- Status: Accepted (Phase 03)
- Date: 2026-12-01

## Context

The product requires provider independence, several protocol families, model capability tracking without name inference, explicit routing, credential protection, bounded retries, and fragmented streaming support.

## Decision

Define canonical request/response/event types in `omega-provider`. Isolate protocol JSON in adapters behind an `async_trait` interface. Store every capability assertion with provenance (`VendorDocumented`, `UserDeclared`, `Measured`, `Unknown`) and default to conservative unknowns. Reject requests needing undeclared capabilities before network access. Route only through explicit preference, a configured default, or the sole registered adapter. Represent credentials as opaque references resolved by a `SecretStore`, with redacting `Debug` implementations.

## Consequences

- Adding a protocol family requires a new adapter, not changes to the agent loop or canonical types.
- Unsupported capabilities fail closed with `capability.unsupported` rather than being guessed.
- Credentials cannot appear in canonical types, errors, or logs by construction in this crate.
- `async_trait` adds boxed futures; request timeouts and bounded channels keep them bounded.
- Streaming is verified only for OpenAI-compatible Chat Completions in this phase.

## Alternatives considered

- Using provider SDK types in core code: rejected by provider-independence requirement.
- Inferring capabilities from model names: explicitly forbidden by the directive.
- Silent provider fallback on failure: rejected because it changes privacy, cost, and data-sharing expectations.
- Storing raw API keys in configuration: rejected; config already rejects credential-bearing URLs.

## Evidence

Phase 03 research R12-R15. Verified by 22 unit tests, 4 loopback HTTP integration tests, and CLI capability gating in both directions.
