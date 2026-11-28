# Independent review of the registered confirmation

Reviewed 2026-11-29. Scope: round2 raw aggregates, provenance, registered matrix
and generated summary tables. The reviewer wrote the benchmark harness, but not
the index implementations or analyzer, and recomputed the results independently
of `analyze.py`. This is internal cross-review, not external peer review. No new
timings were run and no parallel research track was consulted.

## Evidence and integrity

Sources: [timings](results/round2/timings.csv),
[logical work](results/round2/work.csv),
[environment](results/round2/environment.json),
[generated tables](results/round2/summary.md), and the
[registered plan](CONFIRMATION_PLAN.md).

- Confirmed **363 timed rows and 33 distinct case/variant groups**: three
  registered scenarios, eleven variants, eleven repetitions.
- Every group contains repetitions 0..10 and order positions 0..10 exactly once.
  Every row matches the rotation formula and `Kind::ALL` order in the pinned
  source. ActiveHeap precedes OccupancyTree in that source.
- The recorded source commit is
  `2c3ea0cba241b79029218a9138df04b04d465b12`, with a clean recorded working tree.
  All three Rust source SHA-256 hashes match both that commit and the reviewed
  files. The available release binary matches the recorded binary SHA-256.
- Commands match the registered scenario order, logical CPU 4, Rust 1.100.0,
  1,048,576 slots, 4,194,304 operation budget, 64-sweep cap and explicit seed.
  All three subprocesses returned success and 121 aggregate rows each.
- Trace hashes, output hashes, operation counts, drain counts and drain hashes
  agree across variants within each scenario. Shared variants also retain the
  same trace identities as their corresponding round1 cases.
- All rows satisfy `lifecycle_ns = elapsed_ns + drain_ns`, and active elapsed
  time covers the separately timed update and cleanup work. Logical removal
  and record-write counts reconcile with the operation counts.
- Independently sorting each set of eleven observations and selecting the
  sixth reproduced **all 3 strongest-control rows, 3 ablation rows and 33
  complete median/dispersion rows**, including displayed rounding. The paired
  lifecycle median is correct; it is not the sum of separate medians.

This number audit applies to the listed raw data and generated tables, not to
subsequently edited narrative documents.

## Principal result

Times are observed medians in milliseconds. Ratios divide coverage time by the
best measured control time, so values above one favor the control.

| Scenario | Best active control | Control | Coverage | Ratio | Best lifecycle control | Control | Coverage | Ratio |
|---|---|---:|---:|---:|---|---:|---:|---:|
| sparse_occupancy | occupancy_tree | 12.099766 | 14.336686 | 1.185 | occupancy_tree | 13.771469 | 16.805847 | 1.220 |
| dense_renew | scan | 11.920517 | 15.786090 | 1.324 | scan | 16.148389 | 24.583262 | 1.522 |
| hot_renew | lazy_tree | 12.806582 | 17.897635 | 1.398 | block_tree | 19.325952 | 26.678381 | 1.380 |

Coverage has a higher observed median in **all three registered cases**, for
both active and paired active-plus-drain time. The strongest active and lifecycle
controls need not be the same, as the hot-renewal row demonstrates.

### The sparse-occupancy interpretation matters

This case has 1,048,576 allocated slots but only **16,384 finite deadlines**.
Coverage, occupancy-tree and active-heap all perform zero active actual-record
reads. Occupancy-tree needs no historical coverage certification to maintain
the exact minimum of a singleton group.

Occupancy-tree uses 393,216 bytes of index metadata, compared with coverage's
655,360 bytes. Its active logical summary-write count is 3,145,664, versus
coverage's 7,339,968. These are implementation-level logical events, not hardware
memory transactions or a measured causal attribution of CPU cost.

**ActiveHeap alone does not remove the apparent coverage advantage.** Its active
median is **19.847339 ms**, and its lifecycle median is **20.262766 ms**; coverage
remains faster than this control in the retained run. The active-only heap's
8,650,752-byte metadata still includes inverse positions for every allocated
slot. The simpler occupancy-tree is the control that removes the exception.
Do not replace this result with a narrative that merely omitting inactive heap
nodes explains the earlier timing.

Initial and post-drain metadata capacities agree for all 33 groups. Thus this
confirmation does not measure activation-driven capacity growth; the separate
semantic test covers empty-to-full growth and retained capacity.

## Dispersion and remaining scope

Sparse-occupancy active times retain substantial variation:

| Variant | Active MAD / median | Observed minimum–maximum ms |
|---|---:|---:|
| coverage_tree | 12.936% | 11.325641–17.565410 |
| occupancy_tree | 8.190% | 9.633550–17.464975 |
| active_heap | 1.941% | 18.108416–20.697589 |

The ranges overlap. These measurements support the reported observed ordering,
not a stable hardware speedup or a significance claim. Balanced rotations do not
make serial VM measurements independent or establish physical-core exclusivity.
The three structured traces do not become independent workload distributions by
changing their unused random seed. Absolute cross-round timing changes are not
causal comparisons: the binary and selected logical CPU also changed.

C1 remains supported: dense renewal eliminates active actual-record rereads
(zero versus block-tree's 3,145,728). The total-cost comparison nevertheless
favors a simpler scan. This is evidence that saved record reads alone do not
justify the candidate's added work. It does not prove that coverage can never
help another workload.

**Disposition:** reject this candidate as a demonstrated performance breakthrough
on the present evidence. Preserve its correct invariant and negative results.
The confirmation covers three selected component cases, not a new full eleven-
variant, all-size matrix. No whole-engine superiority, concurrency/durability
integration, or substantive originality claim follows.
