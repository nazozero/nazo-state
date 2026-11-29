# Recovery

## R2 — campaign and adoption review complete

Start with [REPORT.zh_CN.md](REPORT.zh_CN.md), [F_HANDOFF.md](F_HANDOFF.md) and
[MEASUREMENTS.md](MEASUREMENTS.md). This containing commit is the completed
round-seven result checkpoint; R0/R1 below are historical state.

The frozen measured source is `5caadf003f938fecbd262fdb0e618f2c823fde15`, exact
Rust 1.100.0 / Edition 2024. All 390 planned processes, 258,000,000 timed operations
completed with zero failures. There were no replacements or selective reruns.
Independent audits validated every stdout hash, exact histogram and summary.
Read their receipts under `review/`; do not repeat a completed campaign to regain
context. The XZ archive preserves all original stdout and can be audited without
building or timing anything:

```sh
python3 research/minimum-coordination/review/audit_campaign.py \
  --output /tmp/minimum-coordination-audit.json
```

Only `adoption/rejected-candidate-drop.patch` is recommended for F's adoption
review. It changes two methods by 8 insertions / 4 deletions, uses the existing
return value, and passes separate actual-Store/DurableStore tests in debug and
release. The final expression was not part of the frozen timing source; there
is no new measured performance claim for it. Its durable final-health-check
ordering and staged-error-path boundary are explicit in `adoption/REVIEW.md`.

Do not substitute `minimal-baseline.patch`: that initial bundle also contains
the guard array. The allocation deletion is real but hotspot transaction
throughput/CPU regress, so it is not the final recommendation. Explicit fair
unlock is also rejected as a default. Inline/Parked have conditional read-heavy
advantages and retained write/CPU/tail counterexamples. Baseline remains the
general default; no new runtime modes or main merge are proposed.

Current evidence is a native coordination component experiment. F's complete
engine acceptance still needs equivalent semantics/durability and resource
accounting against Kevy Embedded, Redis and Valkey. Shared-guest finite-batch
results do not certify steady-state service tails or bare-metal behavior.

## R1 — source admission complete, finite campaign next

The source freeze contains all controls, the exact `PLAN.json`, the admitted
single ELF and independent source/protocol/ELF reviews. The 18 tiny harness
processes are correctness admission only, not performance data. Four compile-fail
doctests, 14 new native contract tests and 10 inherited tests for the changed
parked writer protocol pass; native tests ran in debug and release.

The independently measured allocator census confirms one guard allocation is
removed per N>0 transaction (32 requested bytes for N=2), with all 528 native
objects destroyed once. Ordinary read/update-Keep have no allocations in either
control. This is an allocation fact, not a throughput, RSS or tail claim.

The exact small patch has also been applied to a detached Baseline checkout:
45 existing tests pass, including persistence/recovery and process-kill cases;
the new durable rejected-candidate lifetime test passes debug/release. Neither
fsync nor commit-before-publication order changes. See the separate receipts.

Next executable command after the source commit is remotely fixed:

```sh
python3 research/minimum-coordination/scripts/run_campaign.py \
  --binary research/minimum-coordination/harness/target/release/bench-coordination \
  --rustc /path/to/rust-1.100.0/bin/rustc \
  --out research/minimum-coordination/results/campaign
```

The runner verifies HEAD against tracked source, admitted source hashes against
the admitted binary, and the exact compiler. No measured input may change during
the campaign. Record all 390 processes or an explicit failure/incomplete result;
do not replace unsuccessful runs. Independent histogram/arithmetic audit and
complete findings, including regressions, follow before the F handoff.

## R0 — restored, implementation and admission in progress

Branch: `research/33-minimum-coordination-round7`, parent
`2f89aa2b9ab9fb4de1cfcd6972629aac03c8a4b9`.

Read README and the independent reviews. Do not repeat prior rounds' completed
campaigns. All new work is confined to `research/minimum-coordination/`.
Production/main and other researchers' branches are unchanged.

Current work: safe transaction guard-array control; rejected-candidate Drop
outside the lock; same-table Mutex, explicit fair transaction release and parked
writer Inline controls. Fixed-count native workloads will replace the former
variable completed read/write mix as the principal performance comparison.
No round-seven performance result is claimed at this checkpoint.

Exact available toolchain (environment-specific):
`/workspace/scratch/2e9d55551e95/toolchain/rustup/toolchains/1.100.0-x86_64-unknown-linux-gnu/bin`.
Cargo dependency cache:
`/workspace/scratch/d692b3b2d8c8/toolchain/cargo`.

Before timing: finish source review and lifecycle tests, freeze the complete
source and binary hashes, publish the source checkpoint, and record the exact
finite condition matrix. Preserve every run, failure and regression. Then audit
the raw data and write the F handoff with concrete patch and semantic boundaries.

The user explicitly prioritizes deleting work/structures, complete execution
paths, fair controls, and jointly better throughput/CPU/memory/tails. Do not
promote a spin protocol or a fairness policy from one isolated hotspot result.
