# P9 callback-boundary and scheduler diagnostic review

## Outcome

The **16 fixed diagnostics all completed**, with **5,760,000 correct public
calls**, **5,664 systematically sampled calls**, zero missing callback boundaries,
and **2,048 retained actual joint samples** (the slowest 64 per role per process).
No fixed source or normal ELF changed; no diagnostic was retried or replaced.

The measurements support a narrow coordination finding and preserve its limits:

- For the hotspot and the shared pair of shards, most time in the retained slow
  operations lies before callback entry. The candidate uses fewer voluntary
  context switches in both repeats.
- Ordinary reads in the shared-shard-pair case are real `Store::read` calls;
  the older `pair` read control is a Keep transaction with write guards.
- **All-256-shard coordination remains unresolved.** Its retained slow ordinary
  reads still spend approximately 99.8–99.96% of their sampled wall time before
  callback entry. The candidate increases voluntary switches and summed worker
  CPU time in both repeats.
- **Fewer context switches do not guarantee lower CPU cost:** the second overlap
  repeat has higher candidate worker CPU, despite fewer switches.

These are instrumented diagnostic observations. They are not normal throughput,
qualified P99/P99.9 results, or a justification for default promotion.

## Fixed lineage and admission

[PLAN.json](../results/phases/PLAN.json) was written before the build or first run,
SHA-256 `e7d1c605da8e8dec1b005e060900d155698ee5e0b60c9338241948edb3f4e927`.
It fixes two repeats, four cases and the F8/candidate comparison, with reversed
backend order across repeats. All cases use eight workers, throughput pass and
50% reads:

| Case | Operation / pattern | Calls per worker | Keys | Payload |
|---|---|---:|---:|---|
| Hot pair | pair / hot | 50,000 | 65,536 | native Vec64 |
| Shared pair of shards | pair-point / shard | 50,000 | 65,536 | native Vec64 |
| Partial overlap | overlap-point / overlap | 50,000 | 65,536 | native Vec64 |
| All 256 shards | all256-point / uniform | 30,000 | 4,096 | native scalar |

All cases use 256 configured shards. `shard` in the pair case means different
keys in the same pair of distinct physical shards, not a single physical shard.
The wide operation explicitly declares one key in each of all 256 shards; this
is not the default behavior of ordinary two-key transactions.

The build used exact Rust 1.100.0, locked/offline Cargo, the existing `phases`
feature and the unchanged normal harness inputs. The diagnostic ELF was copied
to its own path before any run:

- Diagnostic ELF: `artifacts/diagnostic/bench-phases`.
- SHA-256: `5cbf0be53d2bed8a000f994b44e9fd775a6013fb5b4540c3ad192b9f63d6ab29`.
- [BUILD.json](../results/phases/BUILD.json) SHA-256:
  `8f96af5d4e73cd13b6851f1c2908e827a38c2fe0a2554a6f04c711e9b3f5f483`.
- Frozen normal binding:
  [FROZEN.json](../validation/FROZEN.json), SHA-256
  `24fbe94de7d92a13229c0ac5a1947ac1af677a929ba9a18ce5a1a24eccd8cf2f`.

The build and each complete setup→measurement→validation→Drop process held the
common timing flock. All subprocesses inherited the lock descriptor. Compression,
byte-restoration checks and analytical recomputation also held the same lock.
The build and every diagnostic verified all **31 frozen inputs and both normal
ELFs** before and after. A different diagnostic ELF does not inherit normal-ELF
performance measurements, and diagnostic timings do not replace normal ones.

## What the phase boundaries measure

The inherited sampler instruments the existing callback once per 1,024 operations
per worker, starting with operation zero. It records:

- **Pre:** hash computation, lock admission, lookup, and callback-entry
  instrumentation. This is not a direct measurement of lock waiting alone.
- **Callback:** actual callback work, including native replacement construction
  and the payload reads/checks present in that callback.
- **Post:** publication, unlocking, synchronous old-value destruction and return.

For a sampled call the three wall durations partition that call's measured wall
duration. The report below uses sums over the **same retained actual joint
samples**, never sums of separate marginal percentiles. Sampler CPU clocks cover
a slightly different instrumentation window and include their own overhead;
wall minus CPU is not called exact blocked time.

### Before-callback share of the retained slowest joint samples

Each cell below gives repeat 1 / repeat 2. Percentages are the sum of `pre_ns`
divided by the sum of `wall_ns` over that role's retained 64 actual slowest
sampled calls. They are conditional shares in this diagnostic subset, not a
population latency percentile or a comparison of normal performance.

| Case / engine | Read pre share | Write pre share |
|---|---:|---:|
| Hot pair / F8 | 91.715% / 92.879% | 92.423% / 93.755% |
| Hot pair / candidate | 91.076% / 90.574% | 91.479% / 90.215% |
| Shared pair / F8 | 99.897% / 99.697% | 78.355% / 85.294% |
| Shared pair / candidate | 99.320% / 99.361% | 91.528% / 92.040% |
| Partial overlap / F8 | 92.161% / 80.829% | 85.183% / 68.875% |
| Partial overlap / candidate | 75.829% / 76.260% | 74.952% / 71.364% |
| All 256 shards / F8 | 99.821% / 99.961% | 92.468% / 88.670% |
| All 256 shards / candidate | 99.926% / 99.872% | 92.833% / 89.789% |

A lower or higher share alone is not a speed result: its denominator can change,
and time can move between pre/callback/post. In particular, the remaining
before-callback dominance of ordinary reads in the wide case contradicts a claim
that this candidate has eliminated general read blocking.

## Raw scheduler and CPU observations, including adverse results

The following values are independently recomputed from the eight workers' raw
getrusage/CPU-clock snapshots. They include the cost of instrumentation within
the worker loops. Each cell lists repeat 1 / repeat 2; all rows are retained.

| Case | F8 voluntary switches / completed call | Candidate voluntary switches / completed call |
|---|---:|---:|
| Hot pair | 1.304193 / 1.324915 | 0.583492 / 0.626470 |
| Shared pair of shards | 2.613880 / 2.598978 | 0.484583 / 0.473747 |
| Partial overlap | 0.023078 / 0.011320 | 0.000170 / 0.001187 |
| All 256 shards | 2.010696 / 2.567312 | 2.146333 / 2.768771 |

| Case | F8 summed worker CPU, seconds | Candidate summed worker CPU, seconds |
|---|---:|---:|
| Hot pair | 4.274931 / 4.548582 | 2.025452 / 2.284959 |
| Shared pair of shards | 8.669224 / 7.842738 | 2.058287 / 1.924162 |
| Partial overlap | 0.231869 / 0.171591 | 0.136207 / 0.192787 |
| All 256 shards | 8.358121 / 9.368804 | 9.240956 / 9.520284 |

The wide-case candidate has more voluntary switches and more worker CPU in both
repeats. Overlap's second CPU repeat reverses despite its smaller switch count.
These observations prevent equating fewer park/wake opportunities with universally
lower complete-path computation cost.

All 128 worker schedstat pairs were available and monotone. Their summed
runqueue deltas are preserved separately:

| Case | F8 summed runqueue, milliseconds | Candidate summed runqueue, milliseconds |
|---|---:|---:|
| Hot pair | 68.329706 / 36.024602 | 6.301604 / 12.096953 |
| Shared pair of shards | 472.302934 / 188.731428 | 201.620520 / 18.667289 |
| Partial overlap | 2.552210 / 0.144425 | 0.020170 / 0.049292 |
| All 256 shards | 64.070039 / 55.102606 | 87.128631 / 142.176027 |

These are cumulative per-thread runnable-queue accounting deltas over their
snapshot windows. They are not individual sampled-operation runqueue times,
not all blocked time, and not hardware cache-coherence measurements. Sums across
threads overlap in wall time. No wall/CPU/runqueue subtraction is used to assign
a remaining duration to a particular cause.

**Inference from the controlled source change plus these observations:** narrowing
the held-prefix admission window can remove repeated coordination in the specific
hot and shared-pair paths. The evidence does not establish a universal mechanism
that makes every ordinary reader independent of broad transactions. The bounded
fallback and a transaction that truly touches every shard retain meaningful
coordination costs. Normal panel results, including ordinary-load regressions,
remain the adoption gate.

## Sampling limits and complete validation

There are 195 read and 197 write samples in each 50,000-call-per-worker process,
and 118 read plus 122 write samples in each wide process. **None qualifies for
normal P99.9.** Every 1,024th operation is a systematic sample, not a random one:
it can alias the deterministic read/write selector, key stride, shard pattern
and worker role. Two repetitions are descriptive repetitions, not confidence
intervals or sustained-service certification.

The inherited output keeps all marginal exact nanosecond histograms but only
64 slowest actual joint samples per role. This review does not pretend to have
all 5,664 within-call phase associations available; it verifies the 2,048 associations
actually retained. It also checks complete sample counts, each marginal quantile,
the aggregate phase sums, the exact top-64 wall values, and the per-joint identity
`pre + callback + post == wall`. Marginal P99s are never added together.

[ANALYSIS.json](../results/phases/ANALYSIS.json) and
[analyze_phases.py](../results/phases/analyze_phases.py) retain the full per-job
recomputation. [STATE.json](../results/phases/STATE.json) binds all 16 receipts,
including commands, hashes, oracle totals and source-protection checks. Each job
keeps its complete stdout in `stdout.json.gz`, with the original byte hash and
verified lossless restoration; stderr is preserved separately. No adverse repeat,
large post sample or sampler limitation has been discarded.
