# Contributing to OMEGA

## Ground rules

- Work from a clear requirement with an acceptance criterion. If it is not written down, write it down first.
- Keep changes small enough to review. Prefer a working vertical slice to a pile of unintegrated modules.
- Never claim a feature works because its source exists. State which command produced which evidence.
- Preserve user changes. Do not delete unfamiliar files or silently overwrite edited ones.
- No credential, token, `.env`, or private conversation content in commits, tests, fixtures, or logs.

## Development loop

```powershell
cargo fmt --all
cargo check --workspace --all-targets
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

Add an integration test when a change crosses a crate boundary. Add a negative test when a change touches authorization, validation, or permission handling.

## Architectural constraints

1. Respect the tier dependency direction in [ARCHITECTURE.md](docs/ARCHITECTURE.md). No upward dependency; no cycles.
2. Tier 0 crates stay free of I/O, runtime, and provider types.
3. No new `unsafe` without an ADR, documented invariants, and dedicated tests.
4. No provider SDK types in core code. Provider-specific behaviour lives in an adapter.
5. No capability can grant itself a permission. Permissions are granted only by trusted policy.
6. No agent-facing API may transition an improvement to `Approved`/`Released` or access signing authority.

## Commit and evidence discipline

- Commit coherent, buildable units. Verify before committing.
- Do not invent commit hashes or test results.
- Update the relevant phase report and acceptance matrix with the *actual* outcome, including failures.
- If a verification gate fails, keep it explicit. Unrelated work may continue but the blocker remains recorded.

## Documentation

Documentation must describe the implemented system. Do not create empty files to satisfy a filename list. Significant technical choices get an ADR in `docs/adr/`.
