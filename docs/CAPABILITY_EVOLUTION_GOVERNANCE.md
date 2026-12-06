# Capability evolution governance

Status: Phase 00 design. None of this is implemented or verified.

## 1. Purpose

OMEGA must remain useful when self-improvement is disabled, and must be able to prepare improvements that a user can inspect, validate, and explicitly activate. It must never control its own authorization, signing, or release.

## 2. Permission levels

| Level | Name | Allowed | Not allowed |
|---|---|---|---|
| 0 | Disabled | Use installed capabilities only | Create/develop proposals |
| 1 | Capability proposals | Identify gaps; prepare tool/skill/workflow proposals | Modify installed components |
| 2 | Modular development proposals | Prepare candidate changes to authorized extension components | Touch protected trust foundation |
| 3 | Core engineering proposals | Propose source changes to broader harness | Agent-controlled modification of protected security foundation or release |

No level grants the model authority to approve its own release. A general permission to use self-development is not consent to any future specific change or permission expansion.

## 3. Capability-gap classification

A gap is not declared merely because the model failed. Required classification:

`MissingCapability`, `ExistingCapabilityNotDiscovered`, `IncorrectCapabilitySelection`, `InvalidToolArguments`, `InsufficientContext`, `PermissionDenial`, `MissingExternalDependency`, `UnsupportedPlatform`, `TemporaryProviderFailure`, `ResourceExhaustion`, `ImplementationDefect`, `IncorrectModelReasoning`.

Each classification requires evidence. Before proposing a new capability: search existing capabilities, inspect compatible versions, evaluate composition of existing capabilities, check trusted integrations, state the exact unresolved requirement, estimate benefit, and justify development.

A permission denial is never a capability gap to be repaired by weakening security. A platform restriction is never authority to bypass platform protection.

## 4. Proposal lifecycle

`Draft -> Submitted -> UnderReview -> DevelopmentAuthorized -> CandidateAvailable -> ValidationPending -> ValidationPassed|ValidationFailed -> ApprovalPending -> Approved|Rejected -> Released|RolledBack`, plus `Withdrawn` and `Expired`.

Transitions are checked functions. Only trusted interfaces may perform: `UnderReview -> DevelopmentAuthorized`, `ValidationPending -> ValidationPassed/Failed`, `ApprovalPending -> Approved/Rejected`, `Approved -> Released/RolledBack`. The agent-facing API may create, inspect, and attach evidence to proposals only. Approval is never inferred from model output or successful tests.

## 5. Candidate isolation

Distinct spaces: user project workspace, harness source repository, candidate workspace, active installation, protected supervisor state.

Candidate code must not access: release signing authority, supervisor credentials, authorization state, unrelated project secrets, protected audit infrastructure, or unapproved network destinations. Candidate code is not executed merely because it was generated. If adequate isolation is unavailable, preserve the proposal and source artifact for manual development.

## 6. Validation

Categories: functional correctness, compatibility, regression, security/permission review, resource/performance impact, packaging/recovery readiness. Skill-only changes use behavioural evaluation; tools add schema/auth/failure-mode tests; plugins add isolation/lifecycle tests; core Rust changes require full build, regression, migration, and release verification.

Validation binds to exact candidate revision and artifact digest. Changing the candidate invalidates reviews. An AI reviewer is supporting evidence only.

## 7. Human approval and release

The user is shown: proposed improvement, source diff, new dependencies, required permissions, validation results, known limitations, expected resource impact, compatibility impact, and recovery plan. Installation and release are user-controlled, separate from the agent. Rollback must not silently reintroduce known vulnerable versions and must be tested before being claimed safe.

## 8. Task continuation

The original task is stored independently of improvement work: requirements, plan, completed steps, remaining steps, file revisions, verification state, approvals, proposal id, budget. After an approved capability becomes available, re-resolve capabilities, check compatibility and permissions, verify workspace state, and resume from a valid checkpoint. Do not assume the project was unchanged.
