# Trace and measured-result cross-check

## Disposition and reviewer role

This is a cross-check by the **harness author**, using a new block-decomposition
oracle and a separate raw-data reduction. It is not an independent audit of the
harness and is not external peer review. The other reviewer's full numerical and
source-integrity audit remains separate. No benchmark was rerun for this check.

For source `5caadf003f938fecbd262fdb0e618f2c823fde15`, all **390** scheduled
processes are present exactly once, successful, and mapped to the correct
arguments. All threads complete the prescribed count with successful affinity.
The complete measured work is **258,000,000 operations**, with each condition's
own point-call / pair-transaction / private-churn-cycle unit preserved.
All 390 raw stdout hashes match. This cross-check also reconstructs **3,900
quantile-or-null fields** from the exact histograms and **2,142 selected summary
values or nulls** from the raw observations. These counts include null checks;
they must not be described as entirely numeric cells.

The allocation deletion does **not** qualify the guard-array transaction change
for adoption. Its complete-path performance has adverse cases, including the
hot pair. Inline's read-heavy benefits are real observations in this finite
matrix, but its writer-heavy reversals and its fixed participant/reader-drain
cost remain. No general lock replacement follows.

## Independent trace oracle and its limit

The oracle writes `op = 100*b + r`, derives the read phases from
`(37*r + 17*thread) mod 100`, and derives the uniform index as
`(10472901*b + 104729*r + 17*thread) mod count`. A separate direct per-operation
translation matches the full expected count vector for all 28 condition/pass
traces. Exactly `read_percent` of the 100 phases are reads.

For a fixed phase the block stride 10,472,901 is odd, hence coprime to every
power-of-two index count in this matrix. The oracle also enumerates each full
block-cycle index permutation. This proves coverage over that full cycle, not
that a shorter measured batch has already covered every key. For the large
65,536-key ordinary workload, throughput writes reach **65,499 keys** whereas
the shorter latency pass reaches **36,498 keys**. The remaining keys legitimately
have expected version zero. These are deterministic traces, not independent
random write arrivals or perfectly balanced finite histograms.

Pair identities are built independently by zipping equal offsets in shard
pairs `(0,1), (2,3), ..., (14,15)`. Each key appears in exactly one pair, and
its two keys route to different shards. The scalar native keys are independently
generated using the experiment hash and exact shard quotas; their table hashes
and the expected `(native key, write count)` vector hashes are in the JSON.
Hot pairs change exactly two keys. Private churn changes exactly four keys,
one per worker, and an entire remove/insert cycle counts as one write unit.

The raw outputs do **not** archive the actual final per-key value vector. They
record successful completion of the in-process all-key/version/full-byte/String
assertions. This independent oracle verifies the prescribed key trace and
expected counts; it cannot independently reread historical execution state that
was not saved. It must not be called an independent replay of all 258 million
engine operations.

## Baseline versus stack transaction control

Values are three-repeat medians; ranges are observed min/max, not confidence
intervals. Throughput and phase CPU come from unsampled processes. Tail values
come from separate instrumented processes and are shown in microseconds.
Every per-repeat P95/P99/P99.9 for reads and writes, their samples, and all ranges
are retained in `TRACE_AND_RESULTS_REVIEW.json`.

| Condition | Baseline M ops/s [range] | Stack M ops/s [range] | Phase CPU ns/op, Baseline / Stack | Read P99.9 µs, Baseline / Stack | Write P99.9 µs, Baseline / Stack |
|---|---:|---:|---:|---:|---:|
| pair_uniform1 | 7.619 [7.432, 7.620] | 7.671 [7.220, 7.753] | 130.909 / 129.943 | 0.277 / 0.355 | 0.557 / 1.675 |
| pair_uniform4 | 2.044 [1.613, 2.250] | 1.979 [1.709, 2.115] | 808.616 / 873.740 | 197.997 / 195.580 | 206.242 / 217.257 |
| pair_hot4 | 0.798 [0.673, 3.643] | 0.473 [0.407, 0.790] | 1617.775 / 2704.501 | 284.788 / 292.238 | 307.228 / 287.050 |

The hot-pair throughput medians are 0.473 versus 0.798 M/s and phase CPU is
2704.501 versus 1617.775 ns/op. The ranges overlap: one Baseline repeat reaches
3.643 M/s, while Stack ranges from 0.407 to 0.790 M/s. Preserve that large
Baseline variation; do not declare all runs strictly ordered or remove the
high observation as an outlier. Single-thread uniform-pair throughput ranges
also overlap, while Stack's write P99.9 median worsens from 0.557 to 1.675 µs.

The separate ELF/census evidence establishes that a pair guard allocation really
is removed; it does not establish that the complete transaction is faster.
The transformed source also changes deduplication, guard initialization/access
and generated code, while the same contended shard locks and synchronous native
work remain. Changes to execution timing can interact with contention and
scheduling. These are possible explanations to investigate, **not measured
causes** of this regression. No PMU, scheduler trace or isolated intervention
here identifies which mechanism dominates. The sound decision is to retain
the negative result and withhold the guard-array adoption claim.

## Read hotspot and mixed hotspots

Within each slash-separated cell the order is **Baseline / Inline / Parked**.
All values are three-repeat medians. Complete repeat values and ranges, including
P95 and P99, are in the JSON; this small table concentrates on the selection
tradeoff rather than replacing that evidence.

| Condition | M ops/s, B / I / P | Phase CPU ns/op, B / I / P | Read P99.9 µs, B / I / P | Write P99.9 µs, B / I / P |
|---|---:|---:|---:|---:|
| hot_read8 | 9.401 / 190.194 / 189.849 | 678.432 / 21.374 / 23.694 | 20.186 / 0.084 / 0.092 | — / — / — |
| hot99_8 | 6.733 / 23.958 / 27.144 | 759.489 / 142.684 / 111.749 | 24.481 / 2.286 / 4.160 | 212.736 / 76.951 / 142.019 |
| hot90_8 | 5.050 / 5.813 / 7.409 | 907.243 / 1051.583 / 669.827 | 85.406 / 39.555 / 38.104 | 158.780 / 87.085 / 184.336 |
| hot50_8 | 4.451 / 2.765 / 3.808 | 822.470 / 2322.437 / 1009.566 | 97.610 / 141.710 / 63.382 | 137.183 / 143.546 / 177.191 |
| hot_write8 | 4.444 / 3.889 / 3.709 | 688.614 / 1157.558 / 1196.402 | — / — / — | 113.974 / 98.429 / 89.248 |

The pure-read hotspot retains the expected mechanism: the actual Baseline
read path updates one shared reader-count word, while Inline announces on a
participant-specific padded slot. The frozen ELF review confirms the relevant
atomic instructions remain. The timing is consistent with the benefit of
avoiding that one shared read-side RMW location, but does not quantify cache
coherence traffic or prove that all synchronization has disappeared.

Adding writers pays gate closure, reader draining and participant scans. Parked
also pays its writer mutex, trading different admission/waiting behavior. The
99:1 hotspot is favorable here; 90:10 has a tradeoff, including Parked's worse
writer P99.9 than Baseline; at 50:50 both Inline and Parked lose throughput and
CPU relative to Baseline. The pure-write hotspot also loses both throughput and
CPU for the two distributed-reader controls. Lower P99.9 in selected cells
cannot erase those complete-work CPU/throughput reversals.

## Ordinary 90:10 observations

Slash order remains **Baseline / Inline / Parked**. These results are from the
new same-worker fixed-mix batches; they do not retract round six's separate
reader/writer-role regressions, which used a different completion mix and
competition pattern.

| Condition | M ops/s, B / I / P | Phase CPU ns/op, B / I / P | Read P99.9 µs, B / I / P | Write P99.9 µs, B / I / P |
|---|---:|---:|---:|---:|
| uniform90_1 | 42.004 / 50.925 / 49.524 | 23.738 / 19.328 / 20.126 | 0.210 / 0.236 / 0.159 | 0.411 / 0.278 / 0.305 |
| uniform90_4 | 19.106 / 23.955 / 23.065 | 149.397 / 135.829 / 126.211 | 1.097 / 0.758 / 0.867 | 27.307 / 24.986 / 28.399 |
| uniform90_8_large | 6.455 / 11.479 / 11.760 | 488.020 / 431.279 / 463.306 | 90.722 / 20.878 / 24.888 | 190.710 / 65.298 / 101.252 |
| uniform90_8_4k | 4.822 / 5.362 / 6.468 | 705.048 / 765.251 / 651.140 | 93.144 / 80.364 / 56.053 | 192.176 / 239.073 / 201.904 |

This matrix provides additional favorable ordinary read-heavy observations for
Inline/Parked, but it does not satisfy the requested no-cost general default:
the writer-heavy counterexamples above still apply, fixed participant lifetime
and O(shards × participants) slot space remain, and writers still scan local
reader slots. They are conditional research results, not a new production mode
recommendation or a drop-in replacement for all Store capabilities.

## Measurement limits that govern interpretation

- The shortest operation phase is **5.187445 ms**: Baseline,
  `churn_private4_4k`, throughput, repeat 2. The longest is **1.530755591 s**:
  Fair, `pair_hot4`, throughput, repeat 1. Short batches and large repeat ranges
  expose scheduling/setup sensitivity; three repeats are not confidence bounds.
- The smallest positive latency-role count is **8,000**, for hot99 writes.
  Only about eight observations lie above its empirical P99.9 threshold.
  Exact rank arithmetic does not establish a stable service tail.
- Workers finish fixed batches and leave, reducing contention for remaining
  workers. The result is finite-batch makespan plus sampled call latency,
  not a steady-state fixed-concurrency or open-loop response-time experiment.
- Throughput and latency often have different fixed counts. Their ratios and
  key sizes match, but their finite trace prefixes and ending contention differ;
  the two pass results are not simultaneous measurements of one execution.
- Full lifecycle CPU includes initialization, registration, warmup, thread
  preparation and the disclosed ready smaps diagnostic. Phase CPU, epoch-to-Drop
  CPU and whole-subprocess CPU have different boundaries. Preserve their labels.
- RSS/PSS remain snapshots that include harness storage and allocator retention,
  not precise engine allocation counts or peaks. The separate census supplies
  allocation/lifetime evidence and must not be relabeled as RSS.
- No dedicated-host, PMU, NUMA, bounded fairness, durability-speed or
  Kevy/Redis/Valkey full-engine claim follows from this native in-memory matrix.

Reproduce this **analysis only** with `python3
research/minimum-coordination/review/verify_trace_results.py`. It reads the
archived campaign and does not run the engine or rebuild the measured binary.
