# Benchmarks (Phase 14 baseline)

Reproduce with:

```
cargo build --release --bin omega-bench
.\target\release\omega-bench.exe standard
```

## Host (measured, not assumed)

| Field | Value |
|---|---|
| OS | windows |
| Architecture | x86_64 |
| Logical parallelism | 12 |
| Requested profile label | standard |
| Toolchain | rustc/cargo 1.100.1 |

This host is labelled `standard` by the caller. It is not a claim about a defined hardware class, and no cross-platform performance guarantee is made.

## Measured results

| Benchmark | Iterations | p50 (µs) | p95 (µs) | p99 (µs) |
|---|---:|---:|---:|---:|
| capability_discover (200 registered capabilities) | 200 | 55 | 100 | 145 |
| context_assemble (100 fragments, 8,192-token budget) | 200 | 33 | 40 | 45 |
| repository_index (workspace, ~127 files) | 10 | 11,783 | 12,286 | 12,286 |
| tool_read (bounded file read) | 200 | 88 | 101 | 107 |

The harness reports p50/p95/p99 over sorted samples. Timings are local observations only; provider latency is excluded.

## Scale measurements (current build, 2026-12-08)

Reproduced with `omega scale-benchmark --loc <n> --files 1000 --iterations 2`:

| Target LOC | Files | p50 index (µs) | Indexed | Skipped |
|---:|---:|---:|---:|---:|
| 10,000 | 1,000 | 268,750 | 1,000 | 0 |
| 100,000 | 1,000 | 194,029 | 1,000 | 0 |
| 1,000,000 | 1,000 | 289,118 | 1,000 | 0 |
| 5,000,000 | 1,000 | 796,261 | 1,000 | 0 |
| 10,000,000 | 1,000 | 871,626 | 1,000 | 0 |

These are warm-cache observations on one host, not a hardware-independent
guarantee. The benchmark uses a 4 MiB per-file cap; the default repository
index cap is 1 MiB.

## Single-file limits (measured with `omega repo-inspect`)

| File | Result |
|---|---|
| 780,000 bytes / 15,000 lines | indexed; symbol search returned results |
| 2,080,000 bytes / 40,000 lines | skipped by the default 1 MiB cap (`files: 0`) |

## Interpretation

No provider or network latency is included. Capability discovery and context assembly are in-memory and deterministic. Repository indexing is the largest local cost and is proportional to the file set; incremental indexing is not yet implemented, so each measurement is a full rebuild.

## Optimization status

Incremental indexing has since been added: unchanged files reuse their extracted symbols instead of being re-parsed. The scale table above still measures a full rebuild. A future optimization must be measured against this baseline on the same host and workload, and must not weaken correctness, security or evidence quality. Indexing capacity is **not** evidence that an agent can edit a repository of that size end to end; no such task has been run.
