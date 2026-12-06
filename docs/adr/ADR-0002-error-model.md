# ADR-0002: Rich typed errors with safe diagnostic context and a small Result footprint

- Status: Accepted (Phase 01)
- Date: 2026-12-01

## Context

The directive requires every error to carry a stable code, human-readable message, category, retryability, operation identifier, and safe diagnostic context, with no secrets in messages. These fields make a naive error struct larger than 128 bytes, which triggers Clippy's `result_large_err` lint on every public `Result`.

## Decision

Keep all required fields on `OmegaError`. Store the message as `Arc<str>` (a thin pointer) and enable serde's `rc` feature so the type remains serializable. Do not suppress `result_large_err`. Do not add `thiserror`; the derive macros would obscure the explicit, reviewable field set.

Conversions from `std::io::Error` and `serde_json::Error` use generic messages and include only structured, allow-listed context (I/O kind, line, column). Raw error text is never copied into `OmegaError`.

## Consequences

- Errors remain self-describing and safe to persist or display.
- `Result<T>` stays within Clippy's size threshold without lint suppression.
- SQLite and provider failures lose some diagnostic detail; a safe structured diagnostic layer is deferred.
- Serialization requires serde `rc`; this is a small, documented feature addition.

## Alternatives considered

- `anyhow`: untyped errors cannot provide stable codes or retryability.
- `thiserror` with string fields: same size problem and less explicit control over conversions.
- `Box<OmegaError>` in the `Result` alias: adds an allocation to every error path and requires changing every `FromStr`/typed-error signature.
- `Box<BTreeMap<...>>` context: rejected by Clippy's `box_collection` lint because `BTreeMap` is already heap-allocated.
- Allowing `result_large_err`: would hide a real performance signal without addressing it.

## Evidence

Phase 01: `cargo clippy --workspace --all-targets -- -D warnings` exit 0 with no diagnostics after the `Arc<str>` change. The `omega-error` test confirming that a secret-bearing I/O error does not leak its text into Display or JSON passed.
