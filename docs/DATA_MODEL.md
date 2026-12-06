# OMEGA data model (design)

Status: Phase 00 design. Phase 01 implements the Tier 0 subset only.

## 1. Typed identifiers

All identifiers are newtypes over a UUID/string backing and are not interchangeable:

`UserSessionId`, `ProjectId`, `WorkspaceId`, `ConversationId`, `MessageId`, `TaskId`, `PlanId`, `StepId`, `AgentId`, `AgentRunId`, `ProviderId`, `ModelId`, `ToolId`, `SkillId`, `PluginId`, `CapabilityId`, `ExecutionId`, `ProcessId`, `TerminalSessionId`, `BrowserSessionId`, `OperationId`, `EventId`, `ApprovalId`, `CheckpointId`, `ArtifactId`, `ImprovementId`, `CandidateId`, `ValidationId`, `ReleaseId`, `CorrelationId`.

Rule: conversion from untrusted string to identifier goes through a validated parse function that returns a typed error.

## 2. State machines

| Type | States |
|---|---|
| Task | Created, ContextPreparing, Planning, Ready, Running, WaitingForApproval, WaitingForCapability, WaitingForSubagent, Verifying, Suspended, Completed, PartiallyCompleted, Failed, Cancelled, Interrupted |
| Proposal | Draft, Submitted, UnderReview, DevelopmentAuthorized, CandidateAvailable, ValidationPending, ValidationFailed, ValidationPassed, ApprovalPending, Approved, Rejected, Withdrawn, Expired, Released, RolledBack |
| Approval | Pending, Granted, Denied, Expired, Consumed, Revoked |
| Execution | Requested, Authorized, Dispatching, Running, Cancelling, Cancelled, Succeeded, Failed, TimedOut |
| Event delivery | Transient, DurablePending, Delivered, DeadLettered |

Transitions are functions returning `Result<NewState, TransitionError>`. No `bool` flags encode mutually exclusive state.

## 3. Errors

```
OmegaError {
  code: ErrorCode (stable, machine-readable),
  category: ErrorCategory,
  retryable: Retryability { Never, Transient, AfterApproval, AfterUserAction },
  message: String (human readable, no secrets),
  operation: Option<OperationId>,
  correlation: Option<CorrelationId>,
  context: BTreeMap<&'static str, SafeValue>  // allow-list of safe keys
}
```

Serialization is versioned. `SafeValue` is an enum (`Text`, `Count`, `Code`, `Duration`, `PathRef`) and never a raw credential or arbitrary provider payload.

## 4. Events

```
EventEnvelope {
  id: EventId,
  event_type: &'static str,
  schema_version: u32,
  timestamp: Timestamp,
  origin: Origin,
  project: Option<ProjectId>,
  task: Option<TaskId>,
  correlation: Option<CorrelationId>,
  payload: VersionedPayload
}
```

Audit events are a distinct category from debug logs and have separate retention.

## 5. Persistence domains (only where a current requirement exists)

Phase 01: schema metadata / migration ledger, events (durable subset).
Later phases add only domains with implemented features: projects, sessions, messages, tasks, plans, steps, approvals, executions, checkpoints, memory, capability records, verification results, proposals, candidates, releases, artifact references.

No speculative tables. Large output is stored as files and referenced by `ArtifactId`; database rows never hold unbounded process output.

## 6. Versioning and migration

- `schema_version` table with `version`, `applied_at`, `checksum`.
- Migrations are ordered, idempotent, and tested against: fresh DB, one-version-behind DB, corrupted DB.
- Compatibility policy and recovery behaviour are documented per migration before it is written.
- WAL is enabled only after a measured concurrency requirement (SQLite is single-writer).

## 7. Integrity

Every persisted record that participates in authorization carries a digest of its authoritative fields. Approval records additionally bind policy version and expiry. Candidate validation records bind the exact candidate revision and artifact digest; changing the candidate invalidates prior reviews.
