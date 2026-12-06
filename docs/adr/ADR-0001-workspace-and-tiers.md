# ADR-0001: Virtual Cargo workspace with downward-only dependency tiers

- Status: Accepted (Phase 00, implemented in Phase 01)
- Date: 2026-12-01

## Context

The product requires roughly 35 logical responsibility areas but explicitly warns against creating that many crates when separate crates add dependency complexity. The system also needs a strict rule that foundational types do not depend on implementations built above them, and that no dependency cycles exist.

## Decision

Use a virtual Cargo workspace with `resolver = "3"` and `members = ["crates/*"]`. Group responsibilities into six tiers:

- Tier 0: `omega-error`, `omega-types`
- Tier 1: `omega-config`, `omega-events`, `omega-policy` (later)
- Tier 2: `omega-storage`, `omega-runtime`, `omega-context` (later)
- Tier 3: `omega-execution`, `omega-capabilities`, `omega-provider`, `omega-tools`, `omega-skills` (later)
- Tier 4: `omega-agent`, `omega-orchestration`, `omega-cli`, `omega-tui` (later)
- Tier 5 (gated): `omega-evolution`, `omega-supervisor`, `omega-update`, `omega-sdk` (later)

Dependencies point downward only. Tier 0 performs no I/O and has no runtime or provider dependencies, but Tier 0 crates may depend on other Tier 0 crates. Shared package metadata and dependencies are declared once in `[workspace.*]`. `unsafe_code = "forbid"` is inherited by all members.

## Consequences

- `cargo check --workspace` detects cycles because Cargo rejects them.
- New modules can be added as crates without repeatedly restructuring the manifest; a flat `crates/*` glob avoids member-list churn.
- A foundational change cannot accidentally depend on a provider, tool, or agent type.
- Changing a Tier 0 type affects every crate, so Tier 0 APIs must be deliberately small and stable.

## Alternatives considered

- One crate with modules: fewer manifests, but no compiler-enforced boundary between foundational and implementation code.
- One crate per logical component from the directive (35+ crates): high manifest and dependency overhead for components that do not exist yet.
- Non-virtual root package: would force a primary crate at the root and complicate package selection.

## Evidence

Cargo workspaces documentation (Phase 00 research R1). Phase 01: `cargo check --workspace --all-targets` exit 0; `Cargo.lock` generated at workspace root; seven crates compiled with inherited lints.
