# Runner and frozen-plan review

Reviewer: the separate harness author, reviewing the parent researcher's runner
and plan. This is independent of the runner's author, **not** independent of the
harness or the research team as a whole. It is a pre-measurement source review;
no formal campaign was run for this review and no performance winner is asserted.

Reviewed exact files:

- `scripts/run_campaign.py`: SHA-256 `8b2f2bc08d2158e311f04eb4a5df114f1d47627e79a2d64913b007fca666960c`.
- `PLAN.json`: SHA-256 `ae945be5a768f8e73f0e68ec62430da61e5164ae7ccc57c6133ba745587410ce`.

## Disposition

Accepted for the stated exploratory fixed-completed-work campaign after the
source-binding correction below. No remaining source/plan admission blocker was
found. The frozen documentation must describe the schedule as predetermined
rotation and pass reversal, rather than claiming complete positional balance.
The experiment contract's earlier wording “Balanced backend order” was flagged
to the parent for that small documentation correction before source freeze.

## Corrections made before acceptance

1. **Source/ELF admission binding.** The initial runner compared the ELF only
   with the admission ELF hash. That could admit an old binary after edited
   source was committed, then label the old binary with a new source manifest.
   The final runner requires every compiled Rust/manifest input to appear in
   the admission manifest and checks every admitted source hash against disk.
   It also requires tracked measured inputs to equal HEAD and checks measured
   source and binary hashes again after execution. Harness, control and root
   Cargo.lock inputs present in admission are included in that hash check.
2. **Whole-process wall boundary.** The final runner captures subprocess finish
   before compressing/writing its stdout. `wall_s` therefore includes process
   startup, child work and output collection, but excludes parent gzip/file
   storage work. The original placement included that parent work.
3. **Budget and ordering.** Each child timeout is the smaller of 30 seconds and
   the remaining 900-second campaign budget. No new child starts after budget
   exhaustion. Scheduling/kill/serialization/summary overhead is not a hard
   real-time guarantee. Rotation uses `floor(repeat * backend_count / 3)`:
   4 backends -> 0/1/2, 5 -> 0/1/3, 6 -> 0/2/4. The original 4-backend rule
   produced 0/2/0. Three repeats still cannot cover all positions for 4–6
   backends; the reverse pass order is a useful control, not full counterbalance.
4. **Row identity.** Final admission checks each row's backend, operation,
   pattern, thread count, operations per thread, percentage, payload size,
   key count and pass against the scheduled command. It checks all affinity
   results, worker count, each worker's completed count and total read/write mix.

## Independently checked matrix and arithmetic

- 14 conditions, 65 backend-condition pairs, 3 repeats and 2 passes:
  **390 processes**.
- The requested timed operation count over the complete matrix is
  **258,000,000**, counting one point call, one atomic pair transaction or one
  private-key remove/insert cycle according to each condition's declared unit.
- All operation counts are positive multiples of 100. Read/write percentages,
  power-of-two key counts, worker counts and private churn constraints satisfy
  the harness input contract.
- The minimum positive latency-role count in this plan is **8,000**. Zero-role
  pure-read/pure-write cases legitimately have no samples and null quantiles.
  Exact histogram quantiles and 8,000 samples do not establish statistically
  stable P99.9 or service SLOs.
- Each summary group is `(condition, backend, pass)`. Throughput and instrumented
  latency runs are never pooled. Three successful repeat values yield the
  median and min/max of the *per-run* metric. This is not a pooled-request
  percentile, confidence interval, or median of an inverse throughput proxy.

The work denominator is `completed_reads + completed_writes`, identical between
backends for a given condition/pass. `active_cores` is phase process CPU divided
by phase wall. Phase, epoch-to-Drop lifecycle, and construct-to-Drop full-lifecycle
CPU costs use that same completed-work denominator with their distinct recorded
CPU intervals. Full throughput amortizes setup/warmup/diagnostics over timed
completions; it does not count initialization or warmup as extra useful requests.

`process_cpu_s` is the change in RUSAGE_CHILDREN user+system CPU surrounding one
sequential subprocess. It includes the child's oracle preparation and histogram/
JSON construction, unlike the narrower engine intervals; the runner keeps these
fields separate. It does not attribute CPU to individual read/write operations.

Memory fields remain OS snapshots, including harness/worker/sample storage and
allocator retention. Ready-minus-before RSS/PSS differences are signed snapshot
differences, not allocator-byte counts or memory peaks. They must be compared
within the same pass and configuration. Worker finish ratios use the shared epoch
and show finite-batch completion imbalance, not an unbounded-progress guarantee.

## Preservation, failure and audit boundaries

The runner refuses an existing output directory and persists the exact source
receipt, plan, environment and scheduled order before launch. Every launched
process gets a numbered gzip stdout member, raw-stdout hash, stderr, return code,
CPU/wall data and status in the flushed run log. No code selects a better rerun,
retries a failed case, or removes a losing observation. Timeouts and invalid
success rows remain explicit failures. If the global budget stops the matrix,
its full schedule and completed prefix remain visible and `complete` is false.

Summaries skip failed/invalid rows while preserving their logged records and
successful-repeat counts. Final assertions reject incomplete, failed or
source-mutated campaigns. A partial summary must therefore never be reported
as an accepted three-repeat comparison. The final receipt is necessary evidence
for any later numerical report.

The runner does not independently recalculate every printed rate, histogram
quantile or expected per-key final state. That belongs to the separate numerical
and contract audits before interpretation. The future audit should reconstruct
all quantiles from retained exact integer histograms, verify every raw hash,
reproduce schedule/completion counts, recalculate each metric and summary, and
preserve all adverse outcomes. This review does not claim that those future
checks have already happened.
