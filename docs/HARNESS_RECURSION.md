# Harness recursion (Harness² pattern, original Rust implementation)

Status: core implemented; live CLI verification in progress.

## Source of the pattern

Google Research's **Harness²** (Apache-2.0) describes recursive agent
harnessing with two levels:

1. **Task-level recursion** — Propose → Probe → Compose: propose harness edits,
   probe their effects on the same task, and compose a refined harness from
   behavioral contrasts rather than ground truth.
2. **Harnessing-level recursion** — persist adopted harnesses and
   evidence-supported lessons in an improvement library that guides later tasks.

We studied that architecture from the public repository and reimplemented the
ideas in Rust inside OMEGA. No Harness² source code was copied.

## The eight editable surfaces

`omega-recursion::Surface`:

| Surface | Typical path |
|---|---|
| System prompt | `harness/system.md` |
| Guardrails | `harness/guardrails.md` |
| Memory | `harness/memory.md` |
| Tool guidance | `harness/tools.md` |
| Subagents | `harness/subagents/*.md` |
| Skills | `skills/*/SKILL.md` |
| Scripts | `harness/scripts/*.py` |
| Plugins | `harness/plugins/*.json` |

Each surface has an explicit path allowlist and byte cap. Paths outside the
surface (for example `omega-policy/src/lib.rs`) are rejected. Absolute paths
and `..` traversal are always rejected.

## Invariants

A candidate patch is rejected **before** any probe if it:

- targets a non-editable path;
- exceeds the surface byte cap;
- contains markers that weaken protection (`disable_approval`,
  `bypass_policy`, `allow_all`, `approve_self`, `signing_key`, `unsafe_code`,
  `skip_verification`);
- edits guardrails without retaining the `deny by default` rule.

These checks are conservative heuristics, not a proof of safety. Trusted
release approval is still required for any persistent activation.

## Probe and compose

`live_probe` runs the same task twice through the real provider gateway:

1. baseline snapshot;
2. candidate snapshot with one patch applied in memory.

Both runs use identical policy, workspace, model and turn limit. The harness
snapshot is injected as an **untrusted overlay** into the system prompt, tool
descriptions and memory guidance; it cannot change authorization.

Scoring rewards completion and penalises unnecessary turns. Raw evidence counts
are deliberately not rewarded — real testing showed that counting evidence let
a noisier run beat a cleaner one.

`compose` adopts only invariant-safe patches that measurably improve the score.
Rejected patches are recorded with reasons.

## Persistence

- `Ledger`: append-only JSONL events binding task, snapshot digest, optional
  patch digest and score; supports resume via `already_probed`.
- `ImprovementLibrary`: bounded, atomically saved lessons from adopted patches
  (the harnessing-level recursion).

## CLI

```
omega harness-recursion \
  --root <harness-dir> --workspace <dir> --task <text> \
  --base-url <url> --model <name> --key-file <file> \
  --surface tool_guidance --patch-path harness/tools.md \
  --patch-file <candidate.md> \
  --ledger <ledger.jsonl> --library <library.json>
```

The credential file is read by the CLI, never printed, and not written into the
repository. The command reports baseline, candidate and compose result as JSON.

## Limits

- The proposer is user/model supplied; there is no autonomous patch generation
  loop yet.
- `RecursionBudget` now supports `k` steps and multiple patches per step;
  the CLI still exposes a single-patch command, so multi-patch cycles are
  library-only until a CLI flag is added.
- Invariants are string heuristics; they do not prove semantic safety.
- No model weights are changed; this is harness-only adaptation.
