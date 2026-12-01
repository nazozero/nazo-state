# S3 diag-v2 independent review

Reviewed 2026-12-01T01:11:10.924099+00:00. Measured ELF `e5f1aa0db631394e4779b298484730e7995a30f05fe54b1224b44a03a4c8c7a6`.

**36/36 process receipts and 18/18 raw traces pass independent reconstruction.** No new performance run was executed. `P` markers match the exact two process CPU values; every worker interval is inside those markers; worker CPU deltas equal the Rust total; initial counters exclude setup; complete frames and batch-weighted totals equal actual operations; no leftover frame or I/O/parser error exists. RSS/PSS maxima were reconstructed from retained samples.

## Four callers, 4 KiB

| Engine | sync/op q | Mean sync L (µs) | Overlap O | Ops/sync | Singleton share of syncs | Write syscall wall/op (µs) |
|---|---:|---:|---:|---:|---:|---:|
| nazo | 0.409686 | 434.682 | 0.893242 | 2.4409 | 17.93% | 9.943 |
| nazo_parallel | 0.619584 | 579.270 | 1.675143 | 1.6140 | 49.48% | 48.070 |
| kevy | 1.000000 | 780.417 | 3.749866 | 1.0000 | frame parser disabled | 32.298 |

These are medians of each metric; do not multiply them to predict a median throughput. The exact per-window identity `throughput = O/(q L)` and its paired factorization both pass separately for every recorded round.

- Serial q is 0.41312 / 0.40793 / 0.40969; parallel q is 0.62007 / 0.61494 / 0.61958. More independent syncs and smaller batches are repeated observations in the instrumented path.
- A higher sync count is a plausible cause of extra work. It does not by itself quantify CPU attribution: sync wall includes scheduling and I/O waiting, not just CPU; write syscall wall/op also rises markedly; the coordinator performs other waiting and wake work not classified by this probe.
- Single-caller 64 B q is exactly 1.0 for all three engines in all three rounds. This is a useful scope/control result, not evidence of a universal CPU difference.

## Quiet/count calibration prevents a ranking claim

### 4 callers, 4096 B

- ops_s parallel/serial quiet: 0.90499, 0.92986, 1.01350; count: 1.08148, 0.91229, 0.82739. Strict reversal rounds: [0, 2].
- cpu_ns_op parallel/serial quiet: 1.24312, 1.15210, 1.33179; count: 0.96634, 1.17025, 1.24673. Strict reversal rounds: [0].

### 1 callers, 64 B

- ops_s parallel/serial quiet: 1.19447, 1.09794, 0.95232; count: 1.15385, 0.83501, 1.03825. Strict reversal rounds: [1, 2].
- cpu_ns_op parallel/serial quiet: 0.91028, 0.90316, 0.93633; count: 0.73049, 1.36502, 0.95659. Strict reversal rounds: [1].

Four-caller throughput reverses in 2/3 paired rounds and CPU/op in 1/3 when comparing quiet with count passes. Single-caller controls also show reversals. These paired differences contain probe intervention plus short-run/device/scheduling variation. They do not estimate a clean, constant probe overhead. Production comparisons use independent quiet/screen processes. No claim assigns a percentage of the CPU regression specifically to q.

## What S4 can test

A frozen change allowing a second active lane only when at least two requests are already ready can test whether preserving more natural batching reduces sync work and quiet CPU cost. Causal success and production adoption are separate: reducing q while losing throughput or worsening latency verifies a tradeoff, not an adoptable solution.

With only two callers, one active lane and one queued singleton leave the free lane unused until the active sync completes (or another request arrives). This is admission waiting and removes the two-caller independent-progress property of S3. No timer does not mean no wait. The waiting request still owns its shard locks, so mixed20 reader blocking is a concrete guardrail. Preserve this boundary explicitly rather than replacing the two-caller progress case with only a three-caller overlap case.

The parent S4 plan should fix the single threshold, include the declared two-caller 64 B/4 KiB write and mixed20 boundaries, keep three paired quiet repetitions as screening, and compare both against frozen S3 and serial. A lower q is insufficient: require a quiet CPU improvement without the declared throughput/tail/resource regressions before spending on qualified tail confirmation. Do not search additional thresholds after seeing results.

Evidence: `results/diag-v2/independent-trace-audit.json` reconstructs raw trace counts; `results/diag-v2/independent-diagnostic-review.json` retains every paired factor, batch singleton share and quiet/count reversal. This report does not claim current edited source still equals the measured ELF; that ELF and its archived build receipt define this cohort.
