# Phase 32 report — Grand release polish: egress, recursion budget, ADRs

Date: 2026-12-08. Status: complete for locally buildable items.

## 1. Built

- `omega-toolkit::network::EgressPolicy`: allowlist-first host rules, deny wins,
  hostname resolution check, private/loopback blocking for hostnames (DNS
  rebinding protection) while explicit loopback literals remain usable for
  local dev servers. Applied to `web_fetch`, `http_request` and other handlers
  routed through `network.rs`. Configurable via `OMEGA_NETWORK_ALLOW`,
  `OMEGA_NETWORK_DENY`, `OMEGA_NETWORK_ALLOW_PRIVATE`.
- `omega-recursion::RecursionBudget` and `recursion_cycle`: bounded `k`-step,
  multi-patch Propose–Probe–Compose with in-memory probing, invariant filtering
  and real file writes only for adopted patches.
- ADR-0006 (supervisor boundary), ADR-0007 (network egress), ADR-0008
  (development signing).

## 2. Failures found and repaired

- `IpAddr` has no `is_private`/`is_link_local` in this Rust version; switched to
  v4/v6-specific checks.
- Clippy required `EgressPolicy::default` to be derived.
- Initial egress rule blocked explicit loopback literals, which would have
  broken local preview testing; refined to block only hostnames resolving to
  private addresses.

## 3. Evidence

```
cargo clippy --workspace --all-targets -j 1 -- -D warnings → exit 0
cargo test -p omega-toolkit → 7 passed, 0 failed
cargo test -p omega-recursion → 4 passed, 0 failed
```

## 4. Still blocked on user authority/hosts

Git repository and tag, maintainer signing key, CI runners for Linux/macOS,
OS-level supervisor isolation decision, UI files, independent security review.
