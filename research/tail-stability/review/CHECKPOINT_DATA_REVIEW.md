# Independent checkpoint data review

Reviewer: `tail_source_audit`. Scope: the completed **30-run checkpoint campaign only**. Comparator and durability campaigns were still active. This review ran Python/Git reads on CPU 8; it ran no compiler, workload or profiler, changed no measurement inputs, and wrote summaries only to the separately requested temporary output directory.

## Integrity and numerical checks

`python3 research/tail-stability/summarize.py --campaigns checkpoint --output-dir <temporary-directory>` returned exit 0: **30 successful, 30 eligible, zero audit issues**, five conditions with parent/candidate repeats 0, 1 and 2. All planned IDs and their order, source/runner epochs, before/after ELF digests, plan fingerprints, semantic flags, counts and the preserved five-record prefix matched. The first five receipts identify local `45b2c475...` and the next 25 identify published `224a684d...`; their exact mappings remain in [SUMMARY_REVIEW.md](SUMMARY_REVIEW.md).

The formal checkpoint byte stream contains 1,457,188 bytes and SHA-256 `fcbd68961f6da8f0ab48f2e4ff2b964ef97ea6810b37c2bf79d0ffe37806481e`. It contains **6,120,000 measured requests, 342 scheduled-second windows and 2,322 checkpoint events**. Smoke and the six uncoordinated records were not read.

A second calculation from the receipt fields, independent of the summarizer's aggregation functions, found no discrepancies in:

- All 3,096 nonempty whole-run/window histogram summaries' quantile ordering and P99.9 gates, including absent operation classes; all window and histogram counts.
- 1,620 flattened histogram fields, CPU component sums and per-operation costs, context switches per operation, request/background-drain throughput, CPU qualification and checkpoint elapsed-time summaries.
- All 1,338 aggregate metric spreads, 285 within-repeat ratios and 95 ratio spreads. Ratios are candidate/parent within the same repeat before taking their median; no ratio of medians is substituted.

These are checks of saved HDR summaries and derived arithmetic. The receipts do **not** contain individual operation timestamps or complete HDR bucket counts. This review cannot independently reconstruct the returned percentiles from raw samples.

## Exact compiler inputs

The actual [build manifest](../results/build.json) has **12 inputs per variant, 24 checks total**, rather than 13 per variant. Every recorded SHA-256 matched the actual bytes returned by `git show <exact-commit>:<actual-path>`.

| Inputs | Candidate reference | Parent reference | Checks |
|---|---|---|---:|
| `Cargo.toml`, `Cargo.lock`; `src/lib.rs`, `src/store.rs`, `src/durable.rs`, `src/commit.rs`, `src/journal.rs` | `224a684d4eb7e19c7e1a13038c6eb4f74d943d16` | F7 `ac8f72426d1563c524b933df5c50b9980f461033` | 7 + 7 |
| `benchmarks/src/resp.rs`; `research/42-baseline-round7/baseline_store.rs`; `research/tail-stability/bench/Cargo.toml`, `Cargo.lock`, `src/main.rs` | `224a684d4eb7e19c7e1a13038c6eb4f74d943d16` | Same frozen candidate reference | 5 + 5 |

The ELF receipts match candidate `54d037ea11ab3ad0009bb0869167ec2b1774991c2c628dc0b65c15abda93f212` and parent `a35b63fd2946fab186f7d0c8bfe19095b396ca9ea473cee3eaab5678c208c4d8`. Hash checks bind the recorded binaries and selected inputs; they are not a second independent rebuild or a physical hardware attestation.

## Whole-request distributions and cost

Each cell is **median [minimum, maximum] across three run values**. Latency is intended-arrival-to-finish in ms; CPU is native calling-thread cohort CPU in µs/completed request; throughput includes request and explicit background drain. All whole-run P99.9 columns below meet the harness's 100,000-sample reporting gate. That gate does not establish statistical significance.

Read conditions offer 50,000 requests/s for 6 s; mixed20 offers 10,000/s for 15 s; split offers 8,000/s for 15 s with three read lanes and one write lane. All use 1 s continuous warmup, 8,192 keys, 256-byte values, 256 shards, four workers on CPUs 0–3, checkpoint CPU 4 and spin=0.

| Work / CP interval | Variant | P95 ms | P99 ms | P99.9 ms | Cohort CPU µs/op | Throughput ops/s |
|---|---|---:|---:|---:|---:|---:|
| read / 0 ms | parent | 0.165 [0.124, 0.276] | 1.273 [0.573, 1.398] | 4.375 [3.631, 4.948] | 15.707 [14.220, 16.057] | 49996.005 [49995.418, 49997.476] |
| read / 0 ms | candidate | 0.137 [0.100, 0.599] | 0.946 [0.232, 1.610] | 3.932 [1.443, 13.378] | 15.252 [15.115, 15.696] | 49995.131 [49976.138, 49998.348] |
| read / 100 ms | parent | 3.832 [1.814, 8.954] | 13.074 [6.566, 60.424] | 42.238 [24.003, 85.393] | 15.218 [14.123, 15.754] | 49998.053 [49996.813, 49998.079] |
| read / 100 ms | candidate | 0.209 [0.166, 1.035] | 16.466 [1.419, 46.989] | 61.800 [11.657, 100.270] | 18.173 [16.898, 18.822] | 49996.839 [49994.186, 49997.137] |
| mixed20 / 0 ms | parent | 76.546 [15.442, 292.553] | 151.257 [34.865, 500.957] | 193.069 [62.358, 513.278] | 24.206 [21.194, 26.880] | 9999.803 [9994.211, 9999.854] |
| mixed20 / 0 ms | candidate | 13.623 [8.503, 12322.865] | 37.978 [21.299, 12540.969] | 69.075 [53.608, 12641.632] | 22.184 [21.750, 60.490] | 9999.700 [5605.719, 9999.956] |
| mixed20 / 100 ms | parent | 274.989 [21.463, 1061.683] | 582.484 [42.697, 1294.991] | 638.058 [72.679, 1324.351] | 24.257 [21.993, 29.535] | 9978.996 [9919.609, 9999.610] |
| mixed20 / 100 ms | candidate | 63.898 [13.623, 363.332] | 103.088 [38.175, 596.640] | 157.680 [78.840, 651.690] | 24.970 [24.490, 27.313] | 9999.467 [9979.874, 9999.964] |
| split / 100 ms | parent | 3416.261 [3122.659, 6522.143] | 4248.830 [3846.177, 7260.340] | 4412.408 [3997.172, 7457.473] | 30.773 [29.798, 35.645] | 6164.672 [5341.141, 6310.177] |
| split / 100 ms | candidate | 5725.225 [4567.597, 5901.386] | 6442.451 [6366.953, 7268.729] | 6543.114 [6509.560, 7532.970] | 36.091 [32.951, 36.867] | 5569.164 [5301.145, 5577.469] |

## Paired repetitions, including read/write separation

Every entry is **candidate/parent** for that repeat. Each latency cell is `P95 / P99 / P99.9`; `*` marks an observed-only P99.9 ratio because the operation class has fewer than 100,000 samples. `—` means absent, not zero. `CP` is each run's measured-event median / maximum duration ratio. Full unrounded inputs and arrival/queue/service distributions remain in the formal receipts and the reproducible per-run summary.

| Work / CP interval | Repeat | All latency ratios | Read latency ratios | Write latency ratios | Cohort CPU | Throughput incl. BG drain | CP median / max |
|---|---:|---|---|---|---:|---:|---|
| read / 0 ms | 0 | 0.498141 / 0.676557 / 2.703643 | 0.498141 / 0.676557 / 2.703643 | — / — / — | 0.962332 | 0.999953 | — / — |
| read / 0 ms | 1 | 3.622307 / 1.264682 / 0.898876 | 3.622307 / 1.264682 / 0.898876 | — / — / — | 1.103821 | 0.999614 | — / — |
| read / 0 ms | 2 | 0.802366 / 0.404240 / 0.397349 | 0.802366 / 0.404240 / 0.397349 | — / — / — | 0.949883 | 1.000047 | — / — |
| read / 100 ms | 0 | 0.115622 / 0.272505 / 0.723715 | 0.115622 / 0.272505 / 0.723715 | — / — / — | 1.194695 | 0.999981 | 0.908619 / 1.383905 |
| read / 100 ms | 1 | 0.091473 / 0.216157 / 0.485666 | 0.091473 / 0.216157 / 0.485666 | — / — / — | 1.196527 | 0.999976 | 1.312913 / 2.184785 |
| read / 100 ms | 2 | 0.054650 / 3.593985 / 2.373933 | 0.054650 / 3.593985 / 2.373933 | — / — / — | 1.194145 | 0.999947 | 0.876785 / 2.585495 |
| mixed20 / 0 ms | 0 | 0.177975 / 0.251083 / 0.357773 | 0.174334 / 0.251303 / 0.358016 | 0.189706 / 0.250215 / 0.357046* | 1.046728 | 0.999990 | — / — |
| mixed20 / 0 ms | 1 | 798.013845 / 359.699258 / 202.728327 | 808.624044 / 360.376658 / 201.457967 | 766.045849 / 356.920793 / 208.536220* | 2.499018 | 0.560580 | — / — |
| mixed20 / 0 ms | 2 | 0.029066 / 0.042517 / 0.104443 | 0.027675 / 0.041590 / 0.104497 | 0.033983 / 0.045650 / 0.104974* | 0.809149 | 1.000575 | — / — |
| mixed20 / 100 ms | 0 | 0.060185 / 0.079605 / 0.119062 | 0.060061 / 0.079670 / 0.118765 | 0.060714 / 0.079541 / 0.120451* | 1.241907 | 1.000088 | 0.678919 / 0.512568 |
| mixed20 / 100 ms | 1 | 0.049541 / 0.065538 / 0.123562 | 0.048238 / 0.064696 / 0.122430 | 0.054988 / 0.068671 / 0.127256* | 0.829211 | 1.008101 | 0.812295 / 0.556925 |
| mixed20 / 100 ms | 2 | 16.928245 / 13.973907 / 8.966637 | 17.126064 / 14.162917 / 9.022666 | 16.197819 / 13.434299 / 8.815603* | 1.029386 | 0.999986 | 1.178284 / 0.624204 |
| split / 100 ms | 0 | 1.337017 / 1.498519 / 1.475285 | 0.046031 / 0.037106 / 0.282365* | 1.478564 / 1.475691 / 1.463277* | 1.070781 | 0.904747 | 1.033566 / 1.104057 |
| split / 100 ms | 1 | 1.889859 / 1.675027 / 1.636936 | 0.073442 / 0.163135 / 0.471197* | 1.681143 / 1.644139 / 1.632845* | 1.211170 | 0.882569 | 1.027402 / 3.087402 |
| split / 100 ms | 2 | 0.877814 / 1.001155 / 1.010124 | 0.047057 / 0.024093 / 0.047109* | 1.018430 / 1.007901 / 1.012360* | 1.034292 | 0.992512 | 1.040537 / 0.472871 |

## Checkpoint completion and CPU components

The following cells again summarize three run values, not pooled checkpoint events. A checkpoint median column is the median/range of each run's checkpoint median; a maximum column is the median/range of each run's maximum. Worker and background CPU components are aggregated separately, so their medians need not sum to the median of total cohort CPU above. No-checkpoint background CPU is exactly zero.

| Work / CP interval | Variant | Worker µs/op | Background µs/op | CP median ms | CP maximum ms |
|---|---|---:|---:|---:|---:|
| read / 100 ms | parent | 14.050 [13.222, 14.353] | 1.169 [0.901, 1.402] | 6.842 [5.561, 7.115] | 46.734 [29.824, 91.211] |
| read / 100 ms | candidate | 16.669 [15.342, 17.166] | 1.556 [1.007, 2.153] | 6.465 [5.999, 7.301] | 120.830 [65.159, 126.228] |
| mixed20 / 100 ms | parent | 19.193 [15.613, 23.756] | 5.778 [5.064, 6.380] | 8.595 [7.294, 10.272] | 74.759 [69.418, 125.528] |
| mixed20 / 100 ms | candidate | 19.674 [19.021, 21.338] | 5.949 [4.816, 5.975] | 6.982 [6.974, 8.595] | 43.331 [41.635, 64.342] |
| split / 100 ms | parent | 23.921 [23.768, 28.837] | 6.808 [5.877, 7.005] | 6.591 [6.262, 6.737] | 65.440 [22.557, 121.560] |
| split / 100 ms | candidate | 29.265 [26.442, 30.237] | 6.630 [6.509, 6.826] | 6.771 [6.472, 7.010] | 69.644 [57.482, 72.250] |

All **30 process CPU qualification flags are false** because each run records nonzero warmup backlog; two also exceed the 1 ms snapshot lateness bound. These observations remain present. Raw process CPU cannot be relabeled as qualification-passing CPU. Native cohort CPU includes worker and explicit checkpoint calling-thread intervals from the first measured job/event through thread completion, while excluding controller setup/aggregation. It is an alternate documented scope, not proof of exact per-request group-commit attribution. Worker/background and process context-switch counts and per-completed values, CPU brackets, warmup debt, RSS and PSS are retained in `summary.csv`.

## Adverse observation retained

`cp-mixed20-0-candidate-r1` is valid and remains in every applicable calculation. It offered and completed 150,000 requests, with 120,015 reads and 29,985 writes, zero recorded errors and no checkpoint events. Its arrival P95/P99/P99.9 are **12.322865151 / 12.540968959 / 12.641632255 s**. Cohort CPU is **60.49012 µs/op**; request drain is **11.758260560 s**, total work drain **11.758389106 s**, and throughput including background drain **5,605.718618 ops/s**. Only 118,057 requests completed within the measurement deadline.

Its queue P99.9 is 12.641632255 s and service P99.9 is 84.934655 ms; these are separate histogram quantiles and must not be added or subtracted to infer a per-request decomposition. Warmup backlog is 2.060798 ms and CPU snapshot lateness 0.202546 ms. The matching parent repeat gives a whole-run P99.9 ratio of **202.728327×**, CPU ratio **2.499018×** and throughput ratio **0.560580×**. The checkpoint interval was zero; this record does not identify the checkpoint-lock change as the cause of the anomaly. No observation was removed or retried to improve the range.

## Interpretation boundary

The read-with-checkpoint P95 improves in all three pairs, but its cohort CPU ratios are **1.194695, 1.196527, 1.194145**, and its checkpoint maximum-duration ratios are **1.383905, 2.184785, 2.585495**. P99/P99.9 worsen in repeat 2. Thus the strong P95 improvement does not establish a uniformly cheaper or more stable full path.

The split condition shows the predicted tradeoff directly: read P95/P99 paired medians are **0.047057× / 0.037106×**, while write P95/P99 paired medians are **1.478564× / 1.475691×**. Whole-work throughput paired median is **0.904747×** and cohort CPU **1.070781×**. Both operation classes have descriptive-only P99.9. Mixed20 with checkpoints has favorable median ratios but a repeat with P95/P99/P99.9 ratios **16.928245× / 13.973907× / 8.966637×**; its spread cannot support a stable-tail claim.

These results support the already tested lock-admission mechanism and expose costs that a read-only headline would hide. They do not meet the user's full stable-tail/no-throughput-or-CPU-cost objective. Three repetitions on this shared virtualized guest, without raw HDR buckets or PMU evidence, cannot establish physical-core causation, long-term stability or statistical superiority. The comparator/durability campaigns and their final validation remain outside this checkpoint-only review.
