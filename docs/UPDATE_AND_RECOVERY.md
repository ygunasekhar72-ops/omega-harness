# Update integrity and recovery (Phase 12)

Status: implemented and verified on Windows x86_64. The agent-facing release view is read-only.

## 1. Integrity

`TrustedReleaseGate::register_candidate` reads the artifact, computes SHA-256, and refuses registration if it differs from the declared digest. This binds release metadata to exact bytes. Validation evidence also carries the candidate digest; attaching evidence recorded against a different revision is rejected with `release.validation_stale`.

## 2. Lifecycle

`Candidate -> Validated -> Approved -> Active -> RolledBack`, plus `Rejected`. Each step is a checked method on `TrustedReleaseGate`:

- `record_validation` requires all acceptance criteria, a passing security review, and compatibility checks.
- `approve` requires `Validated`.
- `activate` requires `Approved`.
- `rollback` requires an active release, a recorded previous release, and a previous version that is not in the known-vulnerable set.

There is no signing authority in this crate. Cryptographic signatures are deferred until a maintainer-controlled key process is defined.

## 3. Agent boundary

`AgentReleaseView` exposes only `status()` and `active()`. It has no approval, activation, or rollback method. Tests confirm the read-only surface and that evidence attachment never advances proposal state (Phase 11).

## 4. Recovery

Activation records the previously active release. Rollback restores that release and refuses known-vulnerable versions, preventing a "safe" rollback that reintroduces a known defect.

## 5. Verification evidence

- 4 `omega-update` tests: digest mismatch, failed-validation rejection, full register/validate/approve/activate/rollback path, and unapproved-activation rejection.
- CLI `release-verify` with a correct digest: `state=candidate digest_verified=true`, exit 0.
- CLI with a wrong digest: `release.digest_mismatch`, exit 1.
- All workspace gates passed (121 tests, clippy clean).

## 6. Limits

No signed release metadata (TUF/SLSA), persisted installation record, partial-install recovery, automatic rollback on failed startup, or protected supervisor process. These are later phases.
