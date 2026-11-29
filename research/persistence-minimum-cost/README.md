# Independent persistence cost research

Issue: https://github.com/nazozero/nazo-state/issues/49
PR: https://github.com/nazozero/nazo-state/pull/55
Branch: `research/persistence-minimum-cost-20261130`

**Research delivery complete; no unconditional production promotion.** The
minimum candidate preserves the baseline durability contract and reduces write
submission calls. The complete experiment also records recurring single-worker
tail regressions and 4 KiB throughput regressions. F should retain its baseline
unless the candidate passes its target-workload gates.

## Start here

- [Full Chinese report and decision](REPORT.zh_CN.md): all engines, positive and
  adverse results, method and hardware boundaries.
- [First principles](FIRST_PRINCIPLES.zh_CN.md) and [inherited cost model](COST_MODEL.md).
- [Equivalence and disqualifying counterexamples](COMPARABILITY.md).
- [Two-file F handoff](F_HANDOFF.zh_CN.md) and [exact patch](evidence/f-handoff.patch).
- [75-run numerical review](evidence/formal/summary.md),
  [per-run main CSV](evidence/formal/main_runs.csv),
  [8-run lifecycle CSV](evidence/formal/lifecycle_runs.csv),
  [rare extreme tails](evidence/formal/extreme-tails.json).
- [Syscall and readiness diagnostics](evidence/formal/DIAGNOSTICS.zh_CN.md),
  [separate CPU diagnostic](evidence/profile-followup/REVIEW.zh_CN.md).

## Fixed identities

Baseline: `306d40af3cbf2fa591ddc7735064078ce2000903`. Its five production Rust
modules are frozen in `baseline/`; only package naming and absent README metadata
differ. Baseline and candidate are linked into the same optimized benchmark.
Rust 1.100.0, Edition 2024.

Measured full-matrix source: `64edb1cb2b4b1203873b284272819c745368bd77`.
Production changes are exactly `src/journal.rs` + `src/durable.rs`, 71 added / 22
removed lines, unchanged since `a7d808c`. Up to four already-ready frames form one
writev chunk; all chunks retain the existing shared sync. The persistent
wall/monotonic mapping is captured only when a TTL Put needs it. No batching wait,
new queue, payload concatenation, format change or reduced integrity checks.

Full matrix run: [46287709266](https://github.com/nazozero/nazo-state/actions/runs/46287709266).
Source blobs, artifact digest, ELF identity receipts, oracles and HDR/CPU arithmetic
passed 7,558 independent checks. Main has 75 runs × 100,000 operations;
lifecycle has 8 runs. Three repeats are descriptive, not statistical significance.
Memory is process RSS/PSS endpoints. Recovery is a warm-cache reopen. The real
Linux/ext4 guest does not prove physical power-loss behavior or bare-metal isolation.

Optional CPU followup: [46289607711](https://github.com/nazozero/nazo-state/actions/runs/46289607711),
source `e8676080c37230c159f8a04925826ec27417c676`; measured production/benchmark
files are identical to the full-matrix source. These diagnostic runs are separate.

## Reproduce and audit

`bench/README.md` defines workloads and counting. `run.py` requires a frozen ELF
receipt and serializes local campaigns with `/tmp/nazo-state-round5-timing.lock`.
`prepare_evidence.py` records source/compiler/binary/host identities.
`analyze.py` independently validates all 75+8 rows, full-byte and cardinality
oracles, fixed Git blobs, resource arithmetic and every HDR percentile.

`tests/` contains 22 real syscall-fault scenarios. `kevy-audit/` retains minimal
failed-sync visibility and cross-shard crash counterexamples. F integration
passed 57 ordinary tests plus two doctests on the exact public F8 snapshot.

Earlier C1/C2 local pilots and the aborted first CI attempt are retained
separately, including regressions. No incomplete prefix is pooled into the
replacement campaign. The later CPU diagnostic does not replace or erase the
initial failed profiling attempt.

Repository retention is limited to source, reproducible scripts, receipts and
essential per-run/diagnostic aggregates. No WALs, build trees, per-operation
sample files or raw perf streams are committed.
