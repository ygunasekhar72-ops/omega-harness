# Phase 16 report — Production release

Date: 2026-12-03. Status: **reproducible Windows x86_64 packaging verified; signed/cross-platform release not claimed.**

## 1. Phase objective

Prepare release builds, checksums, applicable signatures, third-party notices, dependency audit, documentation, compatibility matrix, known limitations and recovery instructions.

## 2. Research performed

No new research. Prior dependency decisions and research reports are the source for notices and compatibility statements.

## 3. Files created

`scripts/release.ps1`, `THIRD_PARTY_NOTICES.md`, `docs/RELEASE_PROCESS.md`, `dist/manifest.json` (generated), this report.

## 4. Files modified

README, CHANGELOG, acceptance matrix, phase index.

## 5. Exact commands

```
powershell -ExecutionPolicy Bypass -File .\scripts\release.ps1
```

Output (verified):

```
ALL GATES PASSED
Release manifest written: ...\dist\manifest.json
Artifacts: 2
```

`dist/manifest.json` records product `OMEGA`, version `0.1.0`, license `Apache-2.0`, `source_commit: not-a-git-repository`, gate result, and two artifacts with SHA-256 digests:

| Artifact | Bytes | SHA-256 |
|---|---:|---|
| omega-bench.exe | 462,848 | `e5269a359fecdc4a0d1f71e834ef148d9f671d29764099020cd3cb3118f7c6f8` |
| omega-cli.exe | 10,562,560 | `55717f2ea31c698cec11073a99ca63c77ee33bcfb98ae71bfa0140f4100adb4f` |

## 6. Evidence summary

- Full workspace: 132 tests passed, 0 failed.
- fmt/check/clippy (`-D warnings`)/release build: all exit 0.
- Release script regenerated the manifest from the exact binaries on disk.

## 7. Not claimed

- No signatures (no maintainer key process defined).
- No Linux/macOS/Android artifacts.
- No dependency audit/advisory CI gate.
- No hosted-provider verification.
- No complete security claim; see `docs/THREAT_MODEL.md` and the acceptance matrix.

## 8. Acceptance

| ID | Requirement | Classification |
|---|---|---|
| P16-01 | Release build | VERIFIED PASS |
| P16-02 | Checksums | VERIFIED PASS |
| P16-03 | Third-party notices | VERIFIED PASS |
| P16-04 | Compatibility matrix | VERIFIED PASS (Windows x86_64 verified; others targets only) |
| P16-05 | Known limitations disclosed | VERIFIED PASS |
| P16-06 | Recovery instructions | PARTIALLY VERIFIED (digest/rollback documented; install recovery absent) |
| P16-07 | Signatures | NOT IMPLEMENTED |
| P16-08 | Multi-platform artifacts | BLOCKED (no other build hosts) |
| P16-09 | Dependency advisory audit | NOT IMPLEMENTED |
