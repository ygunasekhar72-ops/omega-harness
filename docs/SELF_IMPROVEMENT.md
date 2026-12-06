# Governed self-improvement (Phase 11)

Status: implemented and verified on Windows x86_64. The agent cannot approve or release its own changes.

## 1. Permission levels

`ImprovementLevel` 0-3 enforces the directive's levels: Disabled, CapabilityProposals, ModularDevelopment, CoreEngineering. Level 0 rejects even gap reports. The harness remains fully useful at level 0 because normal tools are unaffected.

## 2. Gap classification

`CapabilityGapReport` records the originating task, project, reason, evidence and number of capabilities searched. Reasons use the twelve classifications from `omega-capabilities`. A permission denial is never classified as a missing capability to be fixed by weakening security; the reason is supplied explicitly by trusted discovery code, not guessed from model failure.

## 3. Proposals

`ImprovementProposal` contains every required field: originating task, project context, gap evidence, target component, current version, proposed change, expected benefit, alternatives, required permissions, dependencies, compatibility impact, security considerations, resource requirements, acceptance criteria, validation plan, rollback requirements and creation time.

## 4. Lifecycle separation

`ProposalState` transitions are checked functions. `AgentProposalApi` implements only `report_gap`, `create`, `inspect`, `attach_evidence`, `record_continuation` and `continuation`. It has **no** method that can advance a proposal to `Approved` or `Released`. `TrustedProposalApi` owns `transition`, `record_validation`, `record_release` and `evidence`. Both share an in-process store; this is not an adversarial boundary, and a separate supervisor process is still required for that claim.

## 5. Task continuation

`TaskContinuation` preserves the original requirements, completed and remaining steps, file revisions, verification state, existing approvals, proposal id and budget. `AgentProposalApi::record_continuation` stores it verbatim; nothing assumes the project stayed unchanged while waiting.

## 6. Verification evidence

- 5 `omega-evolution` tests: level-0 rejection, agent API cannot advance state via evidence, invalid transitions, trusted API approval/release path with digest-bound validation evidence, and continuation preservation.
- CLI `improvement-gap --level 1 ...` produced a classified report with evidence and search count (exit 0).
- CLI `--level 0` returned `evolution.disabled` (exit 1).
- All workspace gates passed.

## 7. Limits

No separate supervisor process, no signed release artifacts, no candidate workspace isolation, no package installation, and no automatic resume after an approved release. These are Phase 12+ work.
