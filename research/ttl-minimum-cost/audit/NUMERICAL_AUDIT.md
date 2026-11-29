# Independent numerical audit: C1, C2, and expiration controls

Audit date: 2026-11-30 (Asia/Shanghai). Scope: issue #50, supporting the handoff to F #42. This document audits saved observations; it does not rerun a benchmark or change a production implementation. **The early 891 rows are reproducible shared-guest observations, not isolated causal performance evidence.** Newly disclosed uncoordinated activity prevents a confident attribution of either lower or higher timings to C1/C2. Sections 1–7 audit C1 and the independent component controls; section 8 separately audits C2. The final source-only extraction is reviewed in section 9, and its separately coordinated 108-row C3 external campaign is audited in section 10. All **999 rows** are retained under their distinct source and protocol identities.

## 0. Coordination correction and interpretation of the early 891 rows

This section supersedes earlier wording that called a measured median difference a definite acceleration, regression, or implementation win. The numeric values, hashes, operation counts, exact histograms, and source/semantic audits remain intact. **Holding our local shared timing lock did not establish mutual exclusion with other participants who were not yet using that lock.** Passing the verifier establishes artifact and arithmetic consistency; it does not establish a causal performance effect.

Two primary coordination disclosures were independently retrieved from F #42:

- [#51 coordination correction, posted 2026-11-29 16:58:08 UTC](https://github.com/nazozero/nazo-state/issues/42#issuecomment-7259316295): its original runner had not used `/tmp/nazo-state-round5-timing.lock`. Six complete prefix observations ran during **16:52:22–16:54:47 UTC**, followed by an interrupted invocation; earlier compilation and short preflight activity were also unlocked. The author stopped the run, retained the prefix without using it for performance conclusions, and changed subsequent setup→measurement→teardown to use the common lock.
- [P8 coordination correction, posted 2026-11-29 17:08:05 UTC](https://github.com/nazozero/nazo-state/issues/42#issuecomment-7259449218): its original runner was also unlocked. It retained 164 complete outputs after ENOSPC, with task 164 executed but its archive lost, and designated the prefix nonexclusive and ineligible for causal acceleration/adoption claims. The comment provides **no precise execution window** for that prefix; subsequent measurement and compilation/testing coordination was changed.

Our recorded campaign intervals on 2026-11-29, in UTC, are:

| Campaign | Recorded start | Recorded completion | Rows |
|---|---|---|---:|
| `full-paths-c1` | 16:29:59 | 16:33:45 | 408 |
| `controls-c1` | 16:34:07 | 16:40:21 | 135 |
| `full-paths-c2` | 16:46:54 | 16:50:53 | 348 |

C2 finished before #51's specifically documented six-row interval. That fact does **not** exclude overlap with #51's earlier compilation/preflight or the unbounded P8 prefix. The available records cannot certify any of the three early campaigns as mutually exclusive, nor establish which particular rows were or were not perturbed. We therefore classify all 891 conservatively as descriptive shared-guest observations, without alleging that every row was actually affected.

All medians, ratios, ranges, tails, and process CPU figures below are descriptive statistics of those saved observations. Nonoverlapping ranges do not repair the missing coordination evidence. They neither prove an algorithmic improvement nor prove that a patch caused a slowdown. Source facts—such as removed value reconstruction, unchanged ordinary paths, exact deadline semantics, retained timer capacity, and the deterministic record-examination counterexample—remain independently checkable. The conservative-minimum counterexample and its recorded logical examination counts are not claims about exclusive CPU time or complete hardware work.

No rows are discarded, no favorable replacements are selected, and no broad matrix is rerun to obtain a preferred outcome. The final C3 campaign waits for the common lock after cross-party coordination; waiting is part of the corrected protocol. Even that cooperative protocol is not physical-core or host isolation. See the parent-owned `COORDINATION.md` for the complete coordination record.

## 1. Completion, provenance, and independent checks

Both complete campaigns pass `verify_results.py`. The verifier does not import either campaign runner. It independently reconstructs the configuration matrix and deterministic randomized order, checks every recorded task and command, recomputes operation counts and timing arithmetic, recomputes nearest-rank quantiles from exact nanosecond frequency tables, merges worker or operation-kind histograms, and reconstructs every summary row from all three repetitions. It neither removes adverse runs nor substitutes another measurement for an outlier.

| Audit item | `full-paths-c1` | `controls-c1` |
|---|---:|---:|
| Completed observations / expected | 408 / 408 | 135 / 135 |
| Unique configurations × repetitions | 136 × 3 | 45 × 3 |
| Recomputed summary rows | 1,325 | 2,289 |
| Measured operation units, excluding lifecycle stages | 531,361,152 | 46,222,362 |
| Actual latency observations | 27,000,000 | 21,621,339 |
| Exact distributions verified, including subdistributions | 324 | 207 |
| Histogram bins verified | 547,238 | 186,906 |
| Exact aggregate unions | 54 worker unions | 54 operation-kind unions |
| Native lifecycle rows | 12 | Not an engine lifecycle campaign |
| Source files bound by manifest/build hashes | 14 | 11 |
| Source files recoverable from campaign `git_head` | 14 | 10 |

The operation units are deliberately heterogeneous: a two-key transaction is one complete operation; a cancel/rearm pair is one complete operation; dense expiration is one whole rearm/sweep/reinsert batch. The operation totals above are an accounting check, **not** a pooled throughput comparison.

All C1 complete-path compile inputs recorded by the manifest match Git objects at `7eb44e102a1e58f635c2f2cd539dae6bbca9cd10`. The Baseline and F7 snapshots also match their separate fixed source commits (`306d40af3cbf2fa591ddc7735064078ce2000903` and `ac8f72426d1563c524b933df5c50b9980f461033`). Controls share that runtime `git_head`, but `controls/runner.py` was untracked at build time. Its byte SHA is identical in the manifest, source-before, source-after, and audited file. Those exact bytes were subsequently committed in `19ee95ebb1a274c96261f2b2abdab6cefc2b778e`, blob `3432271baf4b52a59072dd1d0321d82575e20741`. The runtime `git_head` alone does not reproduce that complete input set; the manifest hashes plus this later blob do. This is a disclosed provenance limitation, not a numerical failure.

For both campaigns the build receipt binds the input hashes before and after the actual release build, the build log, and the measured ELF. The command uses Rust **1.100.0**, `--release --locked --offline`. The manifest reports compiler commit `0ef1bc386059596dada8fb65b50425aab2ea637a` and LLVM 23.1.5. Working-tree and target-binary changes made for later C2 work are reported separately and do not replace the C1 hashes.

| Artifact identity | SHA-256 |
|---|---|
| Full-path C1 manifest | `e4e81163c30886690fccde3896b432b0f37e77439fea2bcd52656c2f0fdc07ab` |
| Full-path C1 measured ELF | `cb376a529f5938a46b2b8a8b684d6240b1200b992ae44d99700b96dad4831257` |
| Full-path C1 raw/decompressed JSONL | `cd972bbae44ab3c1ceec60867dd098d2f62eefff93df7ec0e6cc72fccae361ed` |
| Full-path C1 summary CSV | `8df2ba46a7a660aa2dd5887198d563d158045571a065aecf61b8fb7c6c5e0c6d` |
| Controls C1 manifest | `5b4bf47ad0f0136d6d5b3a903f5ee4fc628fcab3d5468d501a12715965e6d6c6` |
| Controls C1 measured ELF | `c160aefdcbf14c315c3735bedd8d6148afb4b8cb65bfcefc5de2ffa9a6e78c8b` |
| Controls C1 raw/decompressed JSONL | `ccd9c616a3e1837b580dca44e26dc16d01af08b5066d823d6ab4dae692c42766` |
| Controls C1 gzip | `fa8b1903cae68be0f230ab935368b111c274d9e755083235283a5c61c785d653` |
| Controls C1 summary CSV | `22c11258c5409e070f933e6260e83a06c1963abfc0dd70b0c266c3786a8cc366` |

The controls archive decompresses to exactly 1,264,229 bytes; its compressed size is 345,564 bytes. Its 135 per-child stdout hashes also reproduce exactly from the retained JSON observations. The verifier supports either raw JSONL or losslessly compressed JSONL.

Additional checks include:

- Every throughput and latency measurement satisfies `ns/op = elapsed_ns / actual_operations`, `ops/s = actual_operations × 1e9 / elapsed_ns`, and `CPU ns/op = process_cpu_ns / actual_operations` within floating-point serialization tolerance. CPU is process CPU time, including all workers; it is not wall time divided by a thread count.
- Every latency bin has an integer nanosecond value, positive integer count, and strict ascending order. Every P50/P95/P99/P99.9/max is recomputed. P99.9 remains null for a distribution with fewer than 100,000 observations, even if the parent aggregate is larger.
- Each byte worker has the declared number of reads/writes and samples. Its duration fits within the measured barrier-bounded process interval. The combined histogram equals the exact multiset union of the workers, not an average of worker percentiles.
- Every equivalent deterministic return trace agrees across engines and repetitions. Every native key, payload, deadline, residency, and ownership check is asserted by the source-bound child oracle. Twelve lifecycle rows report exactly `created = dropped = verified_values = 2N`.
- Controls operation counts are independently derived from complete-cycle widths and the final drain. Final residents, physical removals, examined entries, and zero outstanding timers match the workload formulas. No final expiry obligation or residual stale-timer history is omitted.

The optional `--trace-checks` mode additionally regenerates return traces in Python. One such pass completed under the shared measurement lock after the C1 measurements: **all 43 complete-path trace groups and all nine component trace groups passed**, including byte-worker checksums and independently counted distinct written keys. It launched no benchmark and followed the shared-lock protocol; that protocol cannot establish exclusion from then-uncoordinated third-party activity. The pass will not be repeated to select favorable runs. The lighter default audit is sufficient for subsequent numerical checks.

## 2. C1 native ordinary paths: recorded medians in both directions

All values below are **median [minimum, maximum] of three separate throughput runs, in ns per complete operation**; lower is better. These native cases have 65,536 keys, 256 shards, and one worker. Ordinary cases run 2,000,000 operations each. `candidate` in the C1 files means the frozen C1 implementation, not a later working-tree candidate. The final column uses the ratio of medians, not the median of paired ratios.

| Complete operation | F7 | C1 | C1 median change |
|---|---:|---:|---:|
| No-TTL read | 44.634 [35.603, 59.794] | 43.235 [35.919, 46.005] | −3.1% |
| Live-TTL read | 143.696 [107.525, 165.518] | 92.052 [91.034, 100.416] | −35.9% |
| No-TTL overwrite | 107.471 [50.594, 133.411] | 77.011 [45.209, 78.482] | −28.3% |
| Two-key no-TTL transaction | 218.633 [183.916, 229.574] | 120.167 [109.834, 140.203] | −45.0% |
| Two-key live-TTL transaction | 175.219 [166.993, 485.031] | 205.885 [194.688, 372.350] | **+17.5%** |
| Two-key mixed-TTL transaction | 158.262 [153.804, 158.369] | 193.312 [177.780, 242.907] | **+22.1%** |
| Scalar-copy renewal through the existing API | 128.279 [101.589, 173.663] | 119.221 [93.450, 158.096] | −7.1% |
| All-no-TTL sweep, 256 shard positions | 223.103 [214.244, 285.370] | 258.520 [234.864, 727.134] | **+15.9%** |
| Live-TTL, none-due sweep, 256 positions | 226.488 [225.143, 248.212] | 387.323 [366.229, 589.950] | **+71.0%** |
| Zero-budget sweep | 42.310 [40.772, 50.170] | 3.042 [2.917, 3.445] | −92.8% |

No-TTL read ranges overlap substantially. F7 already skips the clock for no-TTL reads; these observations cannot establish a new clock-elimination gain there. Two-key no-TTL transaction and zero-budget sweep have lower recorded C1 medians; none-due sweep and mixed-TTL transaction have higher C1 medians and nonoverlapping recorded ranges. Under the coordination limitation in section 0, neither direction is a proven patch effect, and a local favorable ratio is insufficient to approve the entire combined patch.

Timing the latency pass is a different instrumented experiment. For example, the median P99.9 is 548 ns for C1 no-TTL sweep versus 29,768 ns for F7, while C1 has a higher throughput-pass median cost. Both are retained. These three shared-guest runs do not support a fixed-arrival latency SLO or an inference about a causal throughput regression, its absence, or its repair.

## 3. Native expiration API: source facts and recorded costs

The payload cases keep 8,192 live keys, one worker, 256 shards, and identical final bytes/deadlines. Baseline/F7 use the existing atomic update API and reconstruct a `Vec<u8>`; C1 changes the native deadline in place. These are complete public-operation comparisons with a documented API work difference. They are not evidence for a faster expiration index, and they do not measure durable WAL cost.

| Complete operation | F7 ns/op | C1 ns/op | Descriptive F7/C1 median ratio |
|---|---:|---:|---:|
| Renew 64-byte value | 91.788 [87.517, 141.142] | 71.745 [67.683, 75.504] | 1.28× |
| Renew 4,096-byte value | 458.965 [389.552, 760.873] | 74.490 [63.480, 97.111] | 6.16× |
| Cancel then rearm 4,096-byte value | 615.795 [515.573, 665.149] | 101.052 [94.379, 153.800] | 6.09× |

The cancel/rearm row includes **two API calls per measured operation** on every engine. It must not be presented as a single cancellation call. Renewal/cancellation still checks current live identity and preserves value bytes. Native non-Clone ownership and durable recovery are separate functional gates, documented in `PRIOR_ART.md` and `tests/ttl_durable.rs`.

The sampled renewal tails are also retained: 4,096-byte renewal median P99.9 is 481 ns [459, 526] for C1 and 16,352 ns [1,389, 28,375] for F7; cancel/rearm is 443 ns [428, 452] versus 30,100 ns [24,494, 33,933]. The shared host and three repetitions limit how far those tails can be generalized.

## 4. Sparse/dense expiry and actual native destruction

Sparse expiry includes renewal into the past, a complete shard-position sweep, assertion of one physical removal, and reinsertion. Dense expiry includes expiration of every key, complete sweep, every actual removal, and complete reinsertion. Dense results have only 64 whole batches per run and claim no P99.9.

| Complete expiry unit | F7 median [min, max] ns | C1 median [min, max] ns |
|---|---:|---:|
| Sparse, 65,536 keys / 16 shards | 23,287.925 [19,652.510, 40,974.970] | 23,127.894 [17,640.849, 29,828.776] |
| Sparse, 65,536 keys / 256 shards | 1,911.255 [1,451.067, 2,027.125] | 1,787.348 [1,748.742, 3,733.878] |
| Dense 4,096-key batch / 16 shards | 441,142.562 [429,474.500, 487,691.094] | 411,567.875 [410,269.875, 463,075.453] |
| Dense 4,096-key batch / 256 shards | 490,775.156 [463,249.578, 567,173.719] | 552,740.516 [529,721.984, 639,109.188] |

The frozen Baseline sparse/256 median is 5,453.008 ns [5,305.360, 8,346.035], above the recorded F7 and C1 medians. The source still preserves the inherited atomic-summary skip mechanism, but these nonexclusive timings do not independently establish its acceleration or an additional C1 improvement. C1's sparse/256 maximum and dense/256 median are higher than F7's. The 16-shard sparse source path still performs the complete due-shard scan; attributing elapsed time to that scan requires stronger execution evidence than this campaign provides.

Native lifecycle checks retain another set of materially different observations:

| Complete lifecycle stage | F7 median [min, max] ms | C1 median [min, max] ms |
|---|---:|---:|
| Owned 64-byte objects: remove and actually drop 131,072 values | 14.507 [11.420, 17.909] | **28.627 [25.449, 68.856]** |
| Owned 64-byte case: drop now-empty store | 0.388 [0.370, 0.395] | **0.853 [0.739, 1.118]** |
| Inline 4,096-byte objects: remove/drop 8,192 values | 0.998 [0.746, 1.318] | 0.961 [0.744, 1.264] |
| Inline 4,096-byte case: drop now-empty store | 1.800 [1.743, 2.016] | 1.350 [1.338, 2.083] |

Exactly-once destruction succeeds in every row, but successful destruction is not evidence of acceptable cost. The higher recorded owned-value removal times remain visible alongside the lower renewal times; neither is promoted to a definite causal effect under the coordination limitation.

Memory endpoints do not show a material C1 reduction: owned64 after growth reports median PSS 29,491 KiB (F7) versus 29,485 KiB (C1), and after store destruction 14,087 versus 14,081 KiB. Inline4096 reports 53,369 versus 53,371 KiB after growth and 21,705 versus 21,707 KiB after store destruction. These are process endpoints including harness and allocator retention. They do not equate logical deletion, destructor completion, allocator release, and RSS return.

## 5. Byte-path competitor observations: preserve lower Kevy medians

All three engines receive 16-byte keys and 64-byte payloads, with borrowed callbacks for reads and copying overwrites for writes. Each uses its public default/randomly keyed hashing behavior. These are comparable byte-path workloads, not native-value, transaction, durability, or hashing-instruction equivalence. One worker executes 2,000,000 throughput operations; four workers execute 8,000,000 aggregate operations. The table uses aggregate wall-time ns/op.

| Byte workload / workers | F7 median [min, max] | C1 median [min, max] | Kevy 7.0.0 median [min, max] |
|---|---:|---:|---:|
| No-TTL read / 1 | 149.643 [115.579, 158.422] | 121.166 [102.983, 132.400] | 176.727 [135.780, 190.886] |
| No-TTL read / 4 | 71.338 [49.530, 86.775] | 71.267 [61.280, 73.403] | **58.721 [43.840, 60.422]** |
| Mixed read/write / 1 | **137.307 [134.353, 152.203]** | 249.389 [205.047, 537.206] | 215.854 [207.676, 223.728] |
| Mixed read/write / 4 | 172.152 [96.585, 173.756] | 173.188 [111.199, 197.037] | 170.009 [161.821, 425.486] |
| Live-TTL read / 1 | **185.459 [153.566, 220.389]** | 203.000 [161.855, 232.803] | 230.745 [215.996, 270.948] |
| Live-TTL read / 4 | **76.070 [72.058, 78.954]** | 122.061 [71.955, 124.398] | 83.490 [79.534, 97.145] |

Kevy has the lowest recorded four-worker no-TTL read median, with a maximum below C1's minimum in this campaign. C1's recorded single-worker mixed median is 81.6% above F7's. Four-worker mixed medians are close and ranges broad. These are descriptive observations; missing mutual-exclusion evidence prevents a reliable implementation ranking even where ranges do not overlap.

CPU time gives the corresponding resource cost instead of attributing four-worker throughput to a free parallelism gain:

| Byte workload / workers | F7 median CPU ns/op | C1 median CPU ns/op | Kevy median CPU ns/op |
|---|---:|---:|---:|
| No-TTL read / 1 | 147.910 | 120.831 | 175.491 |
| No-TTL read / 4 | 240.440 | 252.509 | 216.304 |
| Mixed read/write / 1 | 135.825 | 238.037 | 214.822 |
| Mixed read/write / 4 | 475.418 | 428.755 | 523.937 |
| Live-TTL read / 1 | 184.234 | 200.961 | 230.218 |
| Live-TTL read / 4 | 278.963 | 356.021 | 307.483 |

The separate latency pass retains 100,000 samples per worker and exact aggregation. Median [min, max] P99.9 in nanoseconds:

| Byte workload / workers | F7 | C1 | Kevy |
|---|---:|---:|---:|
| No-TTL read / 1 | 21,655 [804, 26,005] | 2,178 [611, 26,388] | 2,473 [852, 2,678] |
| No-TTL read / 4 | 2,595 [1,826, 10,471] | **26,759 [5,862, 77,420]** | 13,561 [3,244, 19,369] |
| Mixed read/write / 1 | 14,976 [7,016, 43,180] | 18,121 [1,064, 24,849] | 17,643 [1,895, 17,767] |
| Mixed read/write / 4 | 28,916 [3,449, 99,164] | 33,298 [29,529, 53,089] | 57,597 [51,416, 127,609] |
| Live-TTL read / 1 | 29,563 [2,087, 32,647] | 876 [849, 24,673] | 15,839 [1,097, 33,475] |
| Live-TTL read / 4 | 1,557 [886, 27,039] | 6,729 [776, 42,452] | 18,432 [5,206, 25,697] |

These large run-to-run differences remain in the raw data and summaries. They are not discarded as “noise” to manufacture a stable tail claim. Closed-loop service samples do not measure arrival-queue latency.

## 6. Mature wheel, indexed heap, and direct checks: component evidence

This is a **single-thread logical-time component comparison**, not the complete Store matrix above. It uses identical native records, exact integer nanosecond deadlines, deterministic traces, complete cycles, and final drains. It performs no runtime clock reads. The wheel is the byte-identical Tokio-util 0.7.20 kernel at `5ec9e6b8d5a7111fe9cd35a637bd8b4e4eb1e483`, with a local indexed linked-list adapter. All three source files, original Git blob IDs, SHA-256 values, and MIT license pass the independent provenance check. This does not claim the performance of a complete Tokio runtime or DelayQueue service.

The direct implementation has one conservative minimum and repairs it by a complete table scan; it is stronger than an unconditional scan. The indexed heap supports in-place removal/renewal without duplicate stale events. The direct and heap implementations are local control code; the wheel kernel is original vendored library code. The wheel retains six bitmap-addressed levels of 64 slots and jumps empty time ranges. All deadlines remain within its documented `< 2^36`-tick range, which is about 68.719 seconds when a logical tick denotes one nanosecond. There is no precision rounding and no production runtime dependency.

Median [minimum, maximum] ns per complete trace operation, with full cycles and final drain charged:

| Workload / resident keys | Direct + conservative minimum | Indexed heap | Mature Tokio wheel kernel |
|---|---:|---:|---:|
| No TTL / 4,096 | 29.318 [26.332, 30.360] | 39.209 [23.965, 47.535] | 36.532 [34.239, 36.938] |
| Sparse expiry / 4,096 | 1,881.010 [1,682.742, 1,984.461] | 59.014 [51.570, 65.915] | 40.609 [39.751, 54.697] |
| Concentrated expiry / 4,096 | 61.411 [58.959, 69.958] | 81.650 [67.699, 257.530] | 89.505 [87.800, 89.840] |
| Repeatedly renew old minimum / 4,096 | 5,516.186 [4,323.055, 37,287.987] | 30.099 [24.901, 69.432] | 32.627 [31.480, 90.570] |
| Far-future renewal / 4,096 | 42.900 [35.339, 270.851] | 90.721 [81.102, 108.088] | 82.342 [65.385, 152.596] |
| Cancellation/rearm mix / 4,096 | 34.291 [26.259, 35.368] | 59.587 [57.300, 63.370] | 46.490 [45.246, 143.812] |
| Sparse expiry / 65,536 | 108,605.680 [93,957.823, 111,096.191] | 89.431 [59.114, 89.574] | 75.838 [73.762, 93.242] |
| Repeatedly renew old minimum / 65,536 | 268,702.022 [253,384.116, 271,459.146] | 143.022 [116.833, 230.527] | 138.330 [134.326, 260.395] |
| Concentrated expiry / 65,536 | 80.191 [58.591, 97.364] | 146.503 [118.258, 294.865] | 224.498 [191.145, 290.546] |

The operation counts explain the severe direct-scan counterexamples independently of wall time. In 4,096-key sparse runs, direct checks examine 409,600,000 records for 100,000 removals; heap and wheel examine 100,000. In the repeated-minimum case, direct checks examine 819,204,096 records while the two exact timer structures examine the 4,096 records removed by the final drain. At 65,536 keys those direct totals become 1,638,400,000 and 3,276,865,536. The complete-cycle formulas and every recorded counter are checked by the verifier.

The mature structures perform fewer logical record examinations in these counterexamples; that deterministic work fact does not depend on exclusive timing. Direct checks have lower recorded medians for concentrated expiry, cancellation, and far-future renewal, where repeated due repair is unnecessary. The 4,096-key direct far-renewal maximum of 270.851 ns/op and heap concentrated-expiry maximum of 257.530 ns/op are preserved, as are adverse wheel rows. No competitor is represented only by its favorable median, and none of these time ratios establishes a causal speedup under the coordination limitation.

The component direct table is **not F7's sharded summary implementation**. Dividing these direct times by wheel times and presenting that ratio as a production Nazo speedup would be invalid. Integrating any timer index still owes concurrency, allocation, precise visibility, transaction, durability, native-destructor, and ordinary-record cost validation.

Memory and maintenance costs also prevent a blanket wheel recommendation. The measured record layouts are 56 bytes for direct checks and 64 bytes for heap/wheel, including the always-present handle. No-TTL runs allocate zero dynamic timer nodes, but still pay that record-layout difference and the wheel's fixed structure. After dense or all-key renewal workloads, drained heap/wheel node capacity remains N even though active timers are zero; heap also retains its heap-vector capacity. Node element sizes are 40 bytes for the heap and 48 for the wheel, before allocator overhead and separate index vectors. These are type/capacity facts, not standalone RSS deltas. Reported RSS/PSS include the shared trace, oracle, record table, and allocator.

Expiry removal and its owned destruction are charged in the trace. Initial population (`setup_ns`) and final store deallocation (`drop_ns`) are recorded separately; they are not silently included in the ns/op denominator above. A future total-lifecycle comparison must use all of those recorded stages rather than calling steady-state throughput an all-in allocation cost.

## 7. Decision supported by C1 and component controls

The source and functional evidence support a narrow native deadline-only operation that avoids rebuilding the owned value. They preserve the inherited sparse-expiry mechanism and confirm the known repeated-minimum logical-work counterexample; mature indexed structures already address that counterexample without inventing a new algorithm. The early timings do not independently prove an acceleration or slowdown.

**The complete C1 combination lacks adequate evidence to pass an ordinary-path nonregression gate.** This is a withholding-of-promotion decision, not a proven causal regression verdict. No-TTL/none-due sweep, TTL-bearing transactions, single-worker mixed byte operations, four-worker TTL reads, and owned-value removal all have material adverse recorded medians or ranges, and the unresolved coordination confound prevents attributing them—or favorable rows—to the patch. C2 cannot erase C1 or borrow favorable C1 rows to fill missing cases. The minimal handoff therefore retains the independently reviewed narrow API mechanism and exact functional/recovery tests instead of promoting the wider experiment.

There is no physical-core exclusivity, topology, PMU, or arrival-rate validation in these shared-guest measurements. Three repetitions and exact histograms make the evidence inspectable; they do not make it a universal lower bound or a production performance guarantee.

## 8. C2: separately frozen follow-up, not replacement evidence

C2 completed **348/348 observations = 116 configurations × three repetitions**, ending at `2026-11-29T16:50:53Z`. The independent lightweight audit passes all 1,114 summary rows, 270 exact distributions comprising 381,098 bins, 27 worker-histogram unions, and 24,300,000 actual latency observations. It checks 510,480,576 measured operation units plus six native lifecycle rows. All 15 source files match `19ee95ebb1a274c96261f2b2abdab6cefc2b778e`; its frozen C1 comparator matches `7eb44e1:src/store.rs` byte for byte. No extra trace replay or benchmark run was needed for this audit.

| C2 artifact | SHA-256 |
|---|---|
| Manifest | `35b3463c1021378a996fe841b50942a1cb9d56ae5cff951f26027182b431bda0` |
| Measured ELF | `ee3a988999ea0d996d3bf93fe1ed7683b087b5c7b4c8e6ddbb099292ff4994a9` |
| Raw/decompressed JSONL | `56cdc8480c0b2d20d8fecb297a70c716507ea3c8bda0f10a4ab39e83adc2961e` |
| Summary CSV | `b1d9218664739b40d4f9c1d0d149e4fce9e364a2d49aacef3ca002f885ec9b9b` |

C2 removes the dynamic optional-clock state from the sweep loop and uses a protected record collection plus one TTL-presence check for transactions. The source/contract reasoning is reviewed separately in `C2_REVIEW.md` and `SWEEP_CODEGEN.md`. Here the question is the actual complete-path cost.

The next table compares **only observations inside the C2 campaign**, with the frozen F7 and C1 comparators in the same measured ELF. These medians must not be mixed with earlier C1-campaign medians. Values are median [minimum, maximum] ns per complete throughput operation.

| Native operation / shard count | F7 in C2 campaign | Frozen C1 in C2 campaign | C2 |
|---|---:|---:|---:|
| No-TTL read / 256 | 60.242 [55.283, 83.297] | 61.646 [43.008, 81.518] | 58.062 [55.810, 158.047] |
| Live-TTL read / 256 | 121.942 [120.202, 140.413] | 127.199 [103.968, 160.871] | 124.951 [108.729, 152.575] |
| Two-key no-TTL transaction / 256 | 204.061 [200.776, 216.764] | 160.698 [154.811, 246.355] | 178.922 [157.469, 202.020] |
| Two-key TTL transaction / 256 | 269.035 [218.064, 282.480] | 266.406 [255.671, 327.492] | 256.278 [192.316, 312.612] |
| Two-key mixed-TTL transaction / 256 | 206.996 [195.284, 256.424] | 210.916 [195.473, 254.843] | **249.578 [207.131, 305.617]** |
| Eight-key no-TTL read transaction / 256 | 768.779 [538.902, 1,057.575] | 676.549 [613.848, 788.421] | 574.428 [445.383, 580.894] |
| 32-key no-TTL read transaction / 256 | 2,953.804 [2,381.101, 3,596.265] | 2,896.453 [2,284.866, 3,078.019] | 2,770.475 [2,342.983, 2,881.325] |
| 32-key TTL read transaction / 256 | 2,755.027 [2,511.481, 4,315.549] | 3,127.486 [2,994.382, 3,785.359] | **2,982.475 [2,389.917, 4,470.979]** |
| All-no-TTL sweep / 16 | 52.443 [48.071, 55.375] | 14.899 [14.378, 17.447] | 45.657 [41.267, 55.668] |
| None-due TTL sweep / 16 | 51.671 [49.322, 65.808] | 57.172 [51.991, 58.226] | 47.006 [46.067, 54.369] |
| All-no-TTL sweep / 256 | 309.995 [210.390, 415.278] | 263.766 [236.134, 398.410] | **321.687 [259.551, 339.703]** |
| None-due TTL sweep / 256 | 415.408 [252.906, 943.641] | 528.638 [411.517, 651.918] | 291.981 [266.381, 355.303] |
| Zero-budget sweep / 256 | 49.511 [40.426, 51.869] | 3.977 [3.265, 4.056] | 3.108 [2.599, 4.878] |
| Sparse full expiry cycle / 256 | 2,218.541 [2,060.070, 3,193.354] | 1,928.826 [1,701.721, 2,196.801] | 1,773.720 [1,592.119, 2,286.873] |
| Dense 4,096-key full batch / 256 | 722,051.953 [454,882.859, 773,953.109] | 482,806.078 [481,184.500, 484,291.906] | 477,527.625 [454,361.531, 569,183.297] |

Eight- and 32-key workloads are **read-only declared-key transactions**; they are not wider multi-key writes. C2 records lower none-due and some no-TTL transaction medians, but the two-key mixed-TTL median is 20.6% above F7, TTL32 is 8.3% above F7, and all-no-TTL/256 is 3.8% above F7. These percentages describe the saved data only. The unresolved coordination confound prevents treating any direction as a definite implementation effect; the observations do not establish blanket nonregression.

The all-no-TTL/16 case records 45.657 ns/op for C2 and 14.899 for C1. Source inspection establishes that C2 removes C1's lazy sweep clock; these timings do not establish how much that source change contributes to the difference. A lower recorded none-due median cannot be generalized to the all-no-TTL path.

The narrow native expiration API again has lower recorded complete-path medians:

| Payload operation | F7 in C2 campaign | Frozen C1 in C2 campaign | C2 |
|---|---:|---:|---:|
| Renew 4,096 bytes, ns/op | 571.679 [544.910, 705.958] | 82.721 [79.777, 87.092] | 104.071 [87.452, 118.229] |
| Cancel/rearm 4,096 bytes, ns/cycle | 676.039 [672.330, 744.891] | 108.490 [105.945, 134.864] | 114.687 [112.367, 125.563] |

The descriptive F7/C2 median ratios are 5.49× and 5.89×. They are not validated causal speedups. Avoidance of native value reconstruction is independently established by source and identity tests; a new clock/index algorithm is not required to implement that mechanism.

The C2 byte campaign contains **four-worker cases only**. Its single-worker byte behavior was not measured here and must not be filled in with earlier C1 results.

| Four-worker byte workload | F7 wall ns/op | C2 wall ns/op | Kevy wall ns/op |
|---|---:|---:|---:|
| No-TTL read | 61.961 [60.294, 78.581] | 64.227 [57.136, 69.359] | **43.955 [42.540, 60.821]** |
| Mixed read/write | 126.330 [115.798, 160.861] | 134.128 [125.682, 138.243] | 134.815 [105.924, 166.296] |
| Live-TTL read | 73.329 [71.070, 107.036] | 78.687 [77.344, 211.279] | **70.303 [68.960, 72.506]** |

| Four-worker byte workload | F7 median CPU ns/op | C2 median CPU ns/op | Kevy median CPU ns/op |
|---|---:|---:|---:|
| No-TTL read | 222.983 | 229.927 | 168.863 |
| Mixed read/write | 330.705 | **442.016** | 413.511 |
| Live-TTL read | 279.320 | 292.698 | 272.425 |

C2's recorded mixed-byte median CPU per operation is 33.7% above F7's, and Kevy has lower recorded no-TTL and live-TTL read wall medians. These CPU numbers also remain potentially confounded by shared cache, memory, and host interference; process CPU accounting does not establish isolation. The C2 live-TTL read maximum of 211.279 ns/op is retained rather than replaced with a nearer favorable run.

The exact latency distributions preserve adverse tails as well. Four-worker no-TTL read median P99.9 is 21,079 ns [6,043, 22,241] for C2, 2,942 ns [2,228, 6,591] for F7, and 2,425 ns [2,408, 70,995] for Kevy. Mixed byte P99.9 is 71,446 ns [27,104, 76,766], 35,561 ns [24,536, 99,546], and 24,794 ns [23,718, 34,602] respectively. The large Kevy maximum remains visible. Native sparse-expiry median P99.9 is 130,767 ns for C2 versus 90,261 for F7; a favorable throughput observation does not establish favorable tail behavior or a causal effect in either direction.

For actual owned64 destruction, C2 removes/drops 131,072 values in median 20.653 ms [16.348, 25.934], versus F7's 18.867 ms [12.429, 24.461]. These ranges overlap and the severe C1-campaign separation is not reproduced, but C2 still has a higher median. Both report 29,575 KiB median PSS after growth and 14,171 KiB after store destruction. There is no memory-footprint win established by this lifecycle case.

**C2 does not change the minimal handoff decision.** Its source review documents a code-generation change and transaction sampling alternatives, while its recorded timings remain descriptive and potentially confounded. The full combination lacks sufficient evidence for a general nonregression result; that is not proof that it caused every observed adverse difference. Keep all C1 and C2 observations and promote no broad clock/index rewrite on them. The defensible deliverable remains the native expiration API and exact semantic/durability gates, assessed against the final frozen source and its separately coordinated campaign.

## 9. Final extraction review: F7 plus only the expiration API

The final production extraction was independently reviewed against `ac8f72426d1563c524b933df5c50b9980f461033`. This is a **source/semantics review of a third implementation**, not a relabeling of either measured C1 or C2 candidate.

| Reviewed final production source | SHA-256 |
|---|---|
| `src/store.rs` | `3d13ca99fc29129b875f628bd339b02075389a9c5920913beb959d6d76055a31` |
| `src/durable.rs` | `c0903e0069c1342e9cd12eace59e5051f9d2274727f88f78adeef6737667186e` |

The final Durable review update changes only three documentation lines to explicitly distinguish a full Put from Delete for an elapsed new deadline. Restoring those three earlier comment lines reproduces the prior reviewed SHA `6cac48728978cecef14d6c461877839f2988bc51e16aa94764325ca048ac004c`; executable logic is unchanged. The Store source hash is unchanged.

The complete `src` diff is 57 added / zero removed lines in `store.rs` and 31 added / zero removed lines in `durable.rs`. Seventeen of the Store additions are a failure-before-publication unit test. Existing ordinary read, prepared read, update, remove, transaction, sweep, deadline encoding, journal replay, and commit machinery are unchanged from F7. No record field, summary field, new timer structure, production dependency, background job, transaction sampling scheme, or sweep-clock experiment is introduced. The old `encode_operation` and its existing caller clock reads are restored exactly, rather than shared through a new encoding helper.

**Native publication path.** `Store::set_expiration` hashes the borrowed query, acquires the owning shard write lock, resolves the actual current record, and rejects an absent or expired entry before invoking the commit callback. The callback receives references to the stored key and value. Only after it succeeds does the method lower the existing conservative summary if necessary and publish the authoritative deadline. The record and native value are not replaced, moved, cloned, or serialized by the volatile path. Cancellation can retain an early summary and therefore the inherited later repair cost; this extraction does not pretend to solve the repeated-minimum counterexample. A deadline already in the past becomes logically invisible while physical reclamation remains the existing sweep/removal responsibility.

**Durable publication path.** `Durable::set_expiration` keeps the existing health check before the operation and a second health check after it, including the absent/expired return path. Under the shard guard, it takes a wall/monotonic pair in the same order and uses the same deadline conversion as F7. A newly requested deadline already elapsed at encoding produces a Delete; otherwise it serializes a complete Put containing the actual current value and requested deadline. The existing `append` function serializes before entering the journal committer and waits for the caller's own durable ticket. Only successful completion returns control to native publication.

This order preserves the recovery counterexample: even if an earlier Put expires before replay, a later acknowledged renewal/cancellation contains the value needed to restore the current incarnation. A TTL-only journal delta would not establish that property. A serialization error or append error returns before summary/deadline publication. Serialization failure leaves the journal unmodified; I/O failure continues to use the existing fail-closed committer behavior. Returning false for an absent/expired key neither serializes a value nor appends a TTL mutation. Borrowed lookup does not require cloning an owned key or value.

The review found no new source/semantic blocker. The new durable API intentionally still pays value serialization, a complete WAL record, the existing clock conversion, synchronization, and the held shard write lock. Its native-identity preservation is not a claim that durable renewal is metadata-only I/O or the global minimum possible logging cost.

The final extraction now has its own **existing-test** validation record, separate from the C1/C2 test runs. `api-only-tests.log` records all-feature debug and release suites passing on Rust 1.100.0; each mode includes eight durable-TTL tests passing (plus the ignored subprocess entry point invoked by its parent test) and five native TTL tests passing. The retained preceding log records strict all-target/all-feature Clippy with `-D warnings` and no-default-feature tests passing; the completion log also records the earlier format check as passed. Relevant existing coverage is native non-Clone identity, renewal/cancellation recovery beyond the old deadline, shortened/past expiration, older-incarnation nonrevival, absent/expired no-WAL behavior, serializer rollback, actual journal failure, and acknowledged renewal/cancellation after child-process kill. The process-kill test does not simulate physical power loss.

The first all-feature compilation stopped with actual `ENOSPC`/LLVM output-write errors before completing the gate. That failure remains in `api-only-tests-disk-full.log`; only the interrupted all-feature gates were rerun after relocating the reproducible build target. This is a disclosed infrastructure interruption, not a discarded correctness failure or a replaced performance observation. The completion log SHA-256 is `78dd4593249d4cc681833eac5eab77287fd288c02154b4c01e99d4e78ec7d548`; the retained disk-full log SHA-256 is `21931372a6b664c425a496dd435fc03e67880ba6c5e7e7711770f23fc5b5102f`. This reviewer read the final logs and source; no additional test, failure replay, or benchmark was launched for this update.

The C1/C2 5–6× payload median ratios remain descriptive observations and are **neither causal speedup evidence nor measurements of these final source hashes**. Avoiding value reconstruction is supported by source and identity tests instead. Any final external campaign supports only the exact paths and protocol in its own source-bound manifest and coordination record. The final handoff should make three boundaries explicit: unchanged F7 ordinary source paths; full-Put durability and tested recovery semantics for the added API; and no general performance claim beyond the actual source-bound, appropriately qualified observations.

## 10. Final C3 public TTL APIs: 108-row independent numerical audit

### Source, coordination, completion, and counts

`external-c3` passes the independent lightweight audit: **108/108 rows = 36 configurations × three repetitions**, with all 13 source inputs recoverable from `30c0b49348c69b36f74a5bd006098730a9633ca1`. Its Store and Durable hashes are exactly the reviewed final API-only hashes in section 9. The F7 fixture matches `ac8f72426d1563c524b933df5c50b9980f461033`; the external dependencies pin Kevy embedded 7.0.0. The measured release build uses Rust 1.100.0 and locked offline dependencies.

The campaign was queued at **2026-11-29 17:04:48 UTC**, after #51's disclosure but before P8's later disclosure. Its actual measured campaign interval is **17:22:39–17:22:51 UTC**, after both corrections. The source-bound runner holds the shared lock for build and the complete serial setup→measurement→verification→teardown sequence. Waiting for the lock is not a measurement sample. This corrected cooperative protocol permits the narrow configuration-specific comparison below; it does not certify physical host isolation, PMU attribution, or production latency. Earlier C1/C2 timing ratios are not substituted for this final source.

| C3 audit item | Independently verified result |
|---|---:|
| Completed / expected observations | 108 / 108 |
| Unique configurations × repeats | 36 × 3 |
| Recomputed summary rows | 900 |
| Exact latency distributions | 54 |
| Exact histogram bins | 28,605 |
| Actual latency observations | 5,400,000 |
| Measured complete actions | 27,000,000 |
| Measured public API calls | 36,000,000 |
| True boolean returns | 27,000,000 |
| Valid finite TTL-query returns | 9,000,000 |
| Independently reproduced stdout SHA values | 108 / 108 |

| C3 artifact | SHA-256 |
|---|---|
| Manifest | `92e1c1b84e0c597eacabe0d1ff69a3ee6116f8f804ee76055446e6c4b80cf5af` |
| Build receipt | `d8ccbbace58f2984d6fbe2a7d30602921e402fa5923181fa626b5ff1c8bbe766` |
| Measured ELF | `e5557561bbd4584d251f4723d33de359a07fe9d567b4d3eedfdcf4504f5144cc` |
| Raw/decompressed JSONL | `80bf914068d56ee268254bad4f91a7b58d040fb1f9f0344f94e2244c9fa599c9` |
| Gzip archive | `7f84b4dc4aba126c0316308b509eca3056708e4a1cbc0b8acb7fd6b87049cd02` |
| Summary CSV | `84afb7c2bcc3c17387e8401b6722a6188d298b193f628d9d29c36e973ea45f13` |

The 118,533-byte gzip archive decompresses to exactly 497,377 bytes. All raw/summary/build hashes, deterministic configuration order, repeat coverage, task arguments, timing arithmetic, nearest-rank percentiles, and all min/median/max rows match. There is no preserved campaign failure and no selected replacement run. The audit did not rerun a benchmark or regenerate a workload.

### Matched operation contracts and explicit differences

Each process has one application thread, 256 shards, 8,192 deterministic 16-byte keys, and either 64-byte or 4,096-byte arbitrary payloads. Every key starts with a one-hour TTL. The throughput phase executes 400,000 complete actions; the separate latency phase executes 100,000, after 8,192 warmup actions in each fresh process.

- **Renew:** one public relative-TTL renewal. Both Nazo variants take `Instant::now() + duration` inside the measured wrapper. F7 then uses its existing atomic update API and clones/replaces the `Vec`; final C3 calls `set_expiration` and retains the existing value. Kevy calls its actual public `expire`, including its normal conversion/frame/commit path even without an AOF directory. No engine is given a precomputed absolute deadline.
- **Cancel/rearm:** cancel a finite key, then renew it for one hour. Every action contains **two public calls**; both returns are checked. Reported wall, CPU, and latency units are the complete pair and are never divided by two. This starting state matters: Kevy `persist` returns false for an already permanent key, whereas the native setter returns whether the key is live. The timed trace does not conflate these broader API contracts.
- **TTL query:** F7 and C3 use the same existing public `update(Change::Keep)` path. It acquires the normal write lock and checks liveness, then the callback reads time and returns remaining whole milliseconds. Kevy uses public `ttl_ms`. C3 introduces no dedicated read-only TTL query API and claims no reduction of this path's work.

The TTL result unit is **milliseconds**; the latency-histogram unit is **nanoseconds**. Every timed query return is validated in `(0, 3,600,000]` ms. The final native oracle checks `now < deadline` and a positive precise duration before flooring to whole milliseconds; a finite duration below one millisecond could consequently be reported as zero in that final summary without becoming permanent or absent. Kevy distinguishes finite TTL from permanent `-1` and absent `-2`. The observed final remaining-TTL range across all 108 rows is **3,599,877–3,599,999 ms**, far from any expiry boundary. This campaign does not establish sub-millisecond boundary equivalence or require equal instantaneous remaining TTLs between different processes.

The per-action result is bounded by one for renew/query and two for cancel/rearm. Matching the maximum possible total therefore verifies every timed return, without allowing one successful action to compensate for an invalid action. Every final key, all payload bytes, physical residency, live finite TTL category, and empty expired-event queue are asserted in each child. The verifier independently checks the recorded counts and categories, including a second zero-event check during Kevy teardown. `caller_instant_now_calls` counts only the explicit wrapper/callback reads: a zero for Kevy does **not** mean Kevy's engine performs no clock reads.

Missing-key false returns, query `-2`, the intermediate permanent state and query `-1`, a real 60-second shortening followed by one-hour extension, and sparse cleanup to equal physical state are covered by the source-bound correctness harness. `external-query-verification.json` binds the same source hashes before/after its passing format, strict Clippy, test, and release-build checks; its test log reports five tests passing, including the two public-API/cleanup tests. These checks are not extra performance rows, and neither the 36-row smoke campaign nor a missing-key benchmark is mixed into the formal 108 rows. The measured campaign itself contains live finite keys only.

### Recorded wall cost: median [minimum, maximum]

Units are **ns per complete action**. All three engines are from this same C3 campaign; no earlier C1/C2 number is used.

| Workload / payload bytes | F7 | Final C3 | Kevy 7.0.0 |
|---|---:|---:|---:|
| Renew / 64 | 154.285 [148.365, 329.693] | **111.690 [111.120, 114.041]** | 309.058 [282.783, 317.946] |
| Renew / 4,096 | 537.369 [535.003, 550.403] | **108.315 [98.363, 111.060]** | 363.263 [345.870, 495.111] |
| Cancel/rearm / 64 | 197.296 [181.700, 198.696] | **124.626 [123.545, 147.551]** | 400.221 [364.552, 544.906] |
| Cancel/rearm / 4,096 | 624.763 [608.029, 872.448] | **134.786 [117.692, 146.540]** | 422.434 [413.574, 590.577] |
| TTL query / 64 | **101.751 [95.637, 117.639]** | 102.843 [97.239, 102.893] | 107.149 [106.859, 115.269] |
| TTL query / 4,096 | 108.044 [92.735, 108.210] | 115.914 [103.645, 146.606] | **101.828 [100.853, 104.901]** |

In this recorded configuration, final C3 has lower renewal and cancel/rearm medians for both payload sizes. The descriptive F7/C3 median ratios are **1.38× and 4.96×** for 64/4,096-byte renewal, and **1.58× and 4.64×** for cancel/rearm. The corresponding Kevy/C3 ratios are 2.77×/3.35× and 3.21×/3.13×. These figures belong to the final C3 source and this public in-memory API workload; they are not a general engine or durability speedup claim.

The query control does not improve: C3's 64-byte query median is 1.1% above F7's; its 4,096-byte query median is 7.3% above F7's and 13.8% above Kevy's. The source of the existing native query path is unchanged, so the timing difference alone does not establish added query work caused by the new setter. It does prevent extending the renewal result into a blanket claim about TTL queries.

### Recorded process CPU cost: median [minimum, maximum]

Units remain **CPU ns per complete action**, including both calls for cancel/rearm.

| Workload / payload bytes | F7 | Final C3 | Kevy 7.0.0 |
|---|---:|---:|---:|
| Renew / 64 | 154.302 [148.381, 246.635] | 111.702 [111.114, 114.052] | 309.061 [282.803, 317.968] |
| Renew / 4,096 | 537.338 [534.951, 550.413] | 108.219 [98.374, 111.019] | 363.263 [345.871, 494.874] |
| Cancel/rearm / 64 | 197.259 [181.698, 198.713] | 124.617 [123.526, 147.563] | 400.221 [364.575, 439.176] |
| Cancel/rearm / 4,096 | 624.759 [608.022, 750.818] | 134.799 [117.672, 146.495] | 422.332 [413.535, 458.228] |
| TTL query / 64 | 101.761 [95.603, 117.652] | 102.856 [96.443, 102.904] | 107.163 [106.768, 115.281] |
| TTL query / 4,096 | 108.024 [92.712, 108.251] | 115.906 [103.657, 146.266] | 101.840 [100.866, 104.912] |

CPU accounting agrees with the action denominator and preserves the same query counterexample. It is process accounting under the documented shared guest, not proof of exclusive cache or memory-bandwidth use.

### P99.9: preserve the adverse renewal row

Every number is a separately sampled **complete-action P99.9 in ns**, shown as median [minimum, maximum] across three processes. Each underlying distribution has 100,000 observations and is recomputed from exact bins without subtracting timer overhead.

| Workload / payload bytes | F7 | Final C3 | Kevy 7.0.0 |
|---|---:|---:|---:|
| Renew / 64 | 390 [360, 491] | **348 [336, 12,137]** | 11,381 [701, 22,960] |
| Renew / 4,096 | 25,734 [24,130, 40,602] | 364 [302, 420] | 13,148 [2,672, 20,668] |
| Cancel/rearm / 64 | 612 [499, 2,456] | 367 [344, 373] | 18,884 [10,092, 22,693] |
| Cancel/rearm / 4,096 | 35,168 [34,231, 49,824] | 358 [328, 387] | 19,886 [17,684, 33,089] |
| TTL query / 64 | 295 [239, 28,053] | 354 [245, 380] | 314 [289, 362] |
| TTL query / 4,096 | 346 [259, 379] | 390 [265, 429] | 447 [439, 573] |

The final C3 64-byte renewal contains a **12,137 ns P99.9 run**, whereas all three F7 P99.9 values lie between 360 and 491 ns. C3's lower median does not establish uniformly better tails. The adverse C3 row and the large F7/Kevy tails remain in the raw data and every summary; none is replaced. Three closed-loop processes cannot establish a fixed-arrival SLO, queueing latency, or a production tail guarantee.

### Setup, destruction, and memory are separate endpoints

Setup and final destruction are recorded separately and are not folded into the action denominator. F7's timed renewal/cancel action includes replacement and destruction of the copied native `Vec`; C3 retains it. Final native Store destruction drops all remaining payloads synchronously. Kevy teardown first uses public `flushall`, drains all shards' expiration events, then drops Store, charging synchronous payload destruction; empty table metadata can still be released asynchronously. Those teardown paths are explicitly different diagnostic endpoints.

For the 4,096-byte cases, final **destruction wall time in microseconds**, median [min, max], is:

| Prior action workload | F7 | Final C3 | Kevy |
|---|---:|---:|---:|
| Renew | 608.586 [533.033, 1,219.217] | 793.127 [696.853, 1,120.416] | 1,937.869 [1,784.595, 4,101.586] |
| Cancel/rearm | 517.226 [506.259, 1,187.428] | 1,077.226 [794.876, 1,264.689] | 1,931.410 [1,897.864, 2,354.736] |
| TTL query | 644.430 [549.796, 1,220.178] | 1,098.804 [750.162, 1,197.212] | 1,744.222 [1,512.524, 2,090.468] |

C3 therefore does not have a lower recorded median at every lifecycle endpoint. These values remain visible alongside the favorable action measurements; the overlapping ranges and differing teardown mechanisms preclude a general destruction ranking.

Memory endpoints likewise do not show that dropping the values returns their pages immediately. In the 4,096-byte renewal case, median populated/post-drop PSS is 38,088/38,096 KiB for F7, 38,084/38,092 KiB for C3, and 40,136/39,877 KiB for Kevy. The allocator, executable, trace, and process metadata remain included. Synchronous owned-value destruction, empty-table release, and OS-visible RSS/PSS recovery are distinct events; none of these endpoints proves complete allocator reclamation or a leak.

### Scoped final conclusion

The final source and functional tests establish a native metadata-only deadline mutation with preserved identity and full-Put durable recovery. The separately coordinated C3 campaign records lower complete public renewal/cancel action costs under its stated single-thread, live-key, byte-payload configuration. It records no TTL-query improvement and retains a substantial adverse 64-byte renewal tail and higher native destruction medians in some cases.

This is sufficient evidence for the **narrow added API with its stated semantic contract**, while keeping all F7 ordinary source paths unchanged. It does not justify a new expiration algorithm, a broad clock/transaction/sweep rewrite, an assertion of zero-cost TTL query, a durable-WAL throughput claim, or an all-workload/production-tail victory. C3 performs no timed sparse or concentrated expiration; those mechanisms remain covered by the separately qualified component/complete-path evidence and correctness checks. The prior 891 observations remain descriptive and are never upgraded retroactively by the C3 coordination correction.

## Reproduction of this audit

From the repository root:

```sh
python3 research/ttl-minimum-cost/audit/verify_results.py
```

The script is read-only and never calls the measurement runner or Cargo. Its default invocation audits all four named campaigns; passing `external-c3` audits only the final public-API campaign. `--allow-incomplete` can inspect only finished rows of a running campaign and returns `PROVISIONAL_PASS`; it does not claim completion without the final receipt. `--trace-checks` additionally regenerates deterministic return traces for the earlier deterministic campaigns and should run only when no timing campaign is active; it does not synthesize a wall-clock TTL query trace. Raw and compressed rows are both accepted, with the same decompressed hash. `PASS` always refers to artifact/oracle/numerical consistency, and the machine-readable output explicitly does not certify causal performance or host isolation.

Primary evidence: `results/{full-paths-c1,controls-c1,full-paths-c2,external-c3}/{manifest.json,build-receipt.json,receipt.json,runs.jsonl[.gz],summary.csv}`. Related source-contract review: `PRIOR_ART.md`; measurement coordination: `COORDINATION.md`. All quoted result numbers above come from the independently recomputed complete campaigns, with the interpretation limits kept separate from the arithmetic checks.
