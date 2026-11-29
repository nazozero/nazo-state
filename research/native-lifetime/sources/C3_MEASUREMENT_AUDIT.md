# C3 publication-edge support: complete-path measurement audit

## Verdict

Publication-edge death evidence really eliminates the repeated current-root
support-marking step in this implementation. The fixed-count counters match
independent mathematical predictions, and actual optimized machine code
retains acquisition, publication, collection and native payload access. This
is a concrete executable change to the lifetime proof's required work.

It is **not a general complete-path speedup**. Heavy legal hash collisions
under a held old Root make repeated death membership checks expensive. The
16,384-key collision/Root case is slower after all final work is charged.
Concurrent four-writer cases also lose median lifecycle-completion throughput
to the tracing predecessor. At 16,384 keys the concurrent collector's elapsed
work drops from about 381ms to 5ms, yet completed writes decline and measured
reader tails worsen. The experiment distinguishes removal of one cost from
improvement of the whole execution path.

## Evidence identity and independent recomputation

Canonical C3 source: `952fc56362fba0abbf2261f271c47c6ad1fcaac6`.
The fixed-count run records this HEAD. The subsequent concurrent run records
`666b5077a90808df71d96b3d487ede3555fbac27`, which saved the fixed-count data;
**all 22 bound source-file SHA-256 values are identical between campaigns**.
The audit verifies each source against its own recorded Git commit. It does
not assume that a later working tree is unchanged.

- Fixed-count: **72 processes, 72 raw rows, 24 summary rows**, 17.195303s.
- Concurrent: **144 processes, 432 raw role rows, 144 summary rows**, 78.400817s.
- Three repeats for every condition and variant; every process, affinity and
  recorded semantic check passed.
- `scripts/audit_edge.py` independently recomputes **3,384 fixed-count numeric
  cells** and **10,416 concurrent numeric cells**, plus **1,248 empty fields**.
- It reconstructs every original compact JSON stdout line from the CSV and
  matches **all 216 stdout hashes**. Raw/summary hashes match both receipts.
- All 72 fixed-count checksums are independently calculated from mathematical
  key, version and native-identity sequences. They do not depend on either
  collector implementation, allocator addresses or hash iteration order.
- All 72 fixed-count native and metadata accounting checks pass, including
  individual object destruction ledgers. All 72 concurrent candidate runs
  conserve reclaimed views/objects against successful writes; final pending
  views are zero and `N-1` retained owners belong to unchanged current objects.
  All 24 inline-collection runs have exactly one online collection per 64 writes.

The audit author wrote the fixed-count harness and earlier measurement runner;
this is separate mathematical/numeric recomputation, not an independent
second-author implementation audit. `sources/C3_MEASUREMENT_REVIEW.md` records
the separate source review, including fixes to old-Root key/identity checks
and final map key-coverage verification. `results/c3-assembly-audit.json`
records root's review of the actual optimized binaries. No new benchmark was
run and no original raw evidence was edited for this audit.

| Executable | SHA-256 |
| --- | --- |
| Fixed-count Trace Release | `66b0fab3de0a88195c361a9b279380a387c8f2e1995f84ac6426abcb2f7fe469` |
| Fixed-count Edge Release | `aeff1ab4cbb7b15818c860a114c34139d42bbea074f06857c1570352595f3ef7` |
| Concurrent Trace Release | `a4c0e696e7d0c7d9df57621c0353199481568fbe2c6b88dacfa8b6d6d5055bfb` |
| Concurrent Edge Release | `de5d3b079c996e69e1a5328b74c81ae3dfc2592e76317a796dd14adf7e15bf5b` |

Both candidates use Release narrowing/return and retain the SC acquisition
announcement. The labels below abbreviate those two configurations as Trace
and Edge. The Arc controls remain native immutable-map controls with matching
cached-hash directories and publication semantics.

## 1. Fixed-count native paths: retain initialization and final ownership work

Every payload owns 4096 initialized bytes and is non-Clone. Sparse cases make
2,048 successful partial replacements; full cases make 64 commits replacing
all 64 values, for 4,096 native mutations. Current reads, held-old-value checks,
inline collection every 64 commits and final map verification are real native
operations. The same borrowed atomic counters and per-identity destructor
ledger are charged to both variants. These are instrumented complete paths,
not uninstrumented production throughput estimates.

An initial whole Root or one initial Entry remains held throughout updates.
Sparse keys follow `(op * 104729) mod N`; all sizes are powers of two, so the
odd stride is a permutation and collision tests do not select only a short
initial directory prefix. Constant-hash keys remain unequal under full Eq.
Every returned old Root value is checked against its exact original identity;
final iteration checks every key once, current native identity and version.

`Post-setup` includes the update/read/collect loop, releasing the held guard,
final collection, validation, Domain destruction and the completed destructor
ledger. `Lifecycle` additionally includes native allocation and Domain
initialization. The common diagnostic arrays are allocated before that clock
and remain charged in whole-process wall/CPU. Domain initialization currently
performs O(N²) duplicate-key validation; this cost is not silently omitted.

All values below are median [minimum, maximum] over three runs. Ranges are
not confidence intervals. Short cases lasting a few milliseconds are retained
as declared and were not lengthened or tuned after inspecting outcomes.

| Condition / held rights | Trace post-setup ms | Edge post-setup ms | Trace lifecycle ms | Edge lifecycle ms |
| --- | --- | --- | --- | --- |
| 64 sparse / Entry | 3.317 [2.242, 10.130] | 3.846 [3.822, 9.714] | 3.440 [2.330, 10.253] | 3.959 [3.949, 9.849] |
| 64 sparse / Root | 3.596 [2.457, 4.708] | 3.956 [2.459, 4.697] | 3.705 [2.556, 4.825] | 4.061 [2.600, 4.831] |
| 1024 sparse / Entry | 24.532 [22.400, 86.745] | 26.479 [23.707, 100.110] | 26.151 [23.770, 88.974] | 28.142 [25.571, 102.003] |
| 1024 sparse / Root | 29.511 [24.783, 46.192] | 27.083 [24.670, 51.131] | 31.166 [26.311, 48.672] | 28.659 [26.127, 52.519] |
| 16384 sparse / Entry | 832.803 [501.734, 1150.177] | 585.177 [485.658, 595.448] | 940.572 [603.198, 1454.271] | 753.272 [598.259, 762.231] |
| 16384 sparse / Root | 852.756 [487.982, 876.631] | 514.697 [511.582, 521.585] | 972.728 [590.635, 1081.223] | 632.511 [614.126, 635.770] |
| 1024 collision / Entry | 11.070 [9.251, 37.691] | 15.584 [10.804, 17.270] | 12.903 [10.543, 39.359] | 18.721 [15.595, 18.999] |
| 1024 collision / Root | 19.338 [13.222, 98.813] | 21.075 [20.461, 72.824] | 21.162 [14.560, 100.706] | 22.445 [22.256, 75.293] |
| 16384 collision / Entry | 203.334 [162.717, 693.689] | 175.888 [166.596, 344.868] | 351.382 [269.306, 1032.193] | 279.341 [278.828, 640.371] |
| 16384 collision / Root | 239.574 [191.272, 442.601] | 405.542 [341.182, 469.031] | 402.230 [293.311, 592.683] | 516.623 [450.720, 588.472] |
| 64 full / Entry | 6.243 [5.624, 6.783] | 6.816 [6.741, 8.654] | 6.374 [5.742, 6.899] | 6.903 [6.828, 8.777] |
| 64 full / Root | 8.640 [6.401, 53.781] | 10.395 [7.451, 15.136] | 8.860 [6.526, 53.874] | 10.527 [7.536, 15.215] |

Large ordinary-hash sparse cases have favorable Edge medians, but broad Trace
ranges overlap them. For 16,384 keys with a held Root, post-setup medians are
852.756ms versus 514.697ms; complete lifecycle is 972.728ms versus 632.511ms.
The fastest Trace run is nevertheless faster than all three Edge runs on
both intervals. At 64 keys both Entry and Root medians regress. At 1,024 keys
Root improves slightly while Entry regresses. No all-size or all-run victory
is supported.

Full replacement retains existing per-change staging and private-birth
filtering, including their O(N²) work. Edge lifecycle medians are slower:
6.903ms versus 6.374ms with Entry, and 10.527ms versus 8.860ms with Root. A
sparse-death optimization need not win when every publication changes the
whole support set.

### The collision/Root reversal is a complete-path result

At 16,384 keys with a constant hash and held initial Root, Edge's held-phase
collection takes **179.717ms [146.073, 217.305]**, versus Trace
**23.708ms [20.940, 44.658]**. Post-setup rises from **239.574ms** to
**405.542ms**, and complete lifecycle from **402.230ms** to **516.623ms**.
Whole-process CPU medians are **399.834ms** and **523.487ms**, respectively.
This cost remains visible after initialization, final drain and destruction
are accounted for; it is not a throughput-window artifact.

The cached hash locates a collision fibre, but exact historical membership
must compare native pointers within it. These keys legally put the whole
old directory in one fibre. `historical_queries` counts queries, not the
pointer comparisons inside them. A small-looking counter therefore does not
establish O(log N) work or low hardware cost.

For the same 16,384-key ordinary-hash Root case, Edge held collection is only
3.199ms [2.992, 3.775] versus Trace 40.514ms [21.552, 71.741]. The opposite
outcome under equal size/rights and a different legal hash distribution is
central evidence about the representation, not a condition to discard.

## 2. Exact support accounting identifies removed and displaced work

Let N be current map size, U the number of published native replacements,
and R the number of native births owned directly by the final current View
(R=1 for sparse updates and R=N for full replacement). If H old identities
remain protected, native live support after the held phase is exactly
`N + H`; old-domain ownership reported by the collector is `N + H - R`.
After releasing the held guard it is `N - R`, with the current View owning
R. Exclusive Domain destruction then drops all N remaining objects. The
per-identity ledger confirms each constructed object is destroyed once.

For a held initial Root after sparse batch p, `H_p = min(N, 64p)`; for an
Entry, `H_p = 1`. The Edge implementation rechecks pending deaths on every
pass. Its held-phase death examinations are
`U + sum(H_(p-1))`, and final collection adds H. These are implementation
work formulas, **not a lower bound requiring every blocked death to be
retested forever**. The independent audit verifies these quantities exactly.

The following integer counts are identical across all repeats. Collision
cases have the same counts as the matching ordinary-hash size/rights; their
higher fibre-comparison work is not reflected in those counts.

| Condition | Trace marked support sum | Edge death examinations | Edge historical queries | Edge indexed births | Edge held deaths | Edge held indexed owners | Edge max indexed before deaths |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 64 sparse / Entry | 2144 | 2080 | 0 | 2111 | 1 | 64 | 128 |
| 64 sparse / Root | 4160 | 4096 | 4032 | 2111 | 64 | 63 | 127 |
| 1024 sparse / Entry | 33824 | 2080 | 0 | 3071 | 1 | 1024 | 1088 |
| 1024 sparse / Root | 58880 | 27136 | 26112 | 3071 | 1024 | 1023 | 2047 |
| 16384 sparse / Entry | 540704 | 2080 | 0 | 18431 | 1 | 16384 | 16448 |
| 16384 sparse / Root | 574464 | 35840 | 33792 | 18431 | 2048 | 2047 | 18431 |
| 64 full / Entry | 129 | 4097 | 0 | 4096 | 1 | 1 | 4096 |
| 64 full / Root | 192 | 4160 | 4096 | 4096 | 64 | 0 | 4032 |

For the 16,384-key Entry case, repeated marking of 540,704 support identities
is absent in Edge, which examines 2,080 death records and receives 18,431
owners once. For the Root case, Edge instead performs 33,792 historical
membership queries and 35,840 total death examinations. Both still own the
native support required by the same outstanding permission.

These counts cannot be added as interchangeable cost units. Trace
`marked_objects` is unique marked-set cardinality per pass, omitting duplicate
insertion attempts and its subsequent owner sweep. Edge `indexed_births`
counts transfers into a HashMap, not their allocation/growth/cache cost.
`historical_queries` omits each binary-search and collision-fibre comparison.
Edge `marked_objects=0` therefore proves removal of that marking step, not
zero collection work or zero hidden metadata cost.

Holding the initial Root also delays owner arrival. In the 16,384-key sparse
Root case, only 2,047 owners are indexed at the end of the held phase. Releasing
that Root transfers its original 16,384 owners; before dead owners are removed
the index reaches **18,431 entries**. Final-drain medians are 1.736ms for Edge
and 1.485ms for Trace in the ordinary-hash case; Domain-drop medians are
4.767ms and 3.031ms. Those costs are included in the preceding complete
intervals. The ownership responsibility was deferred, not erased.

Max live native counts are sampled after each successful commit in this
single-thread schedule, where no private supersession occurs. Counts for
held Root versus Entry at 16,384 keys reach 18,432 versus 16,449 before a
collection. Index/death counters are entry counts and after-pass/known-stage
observations, not allocator capacity bytes, RSS/PSS or a general concurrent
memory bound. Trace's zero index/death fields mean that mechanism is absent,
not that Trace stores no ownership metadata.

## 3. Concurrent full native path: publication and retirement remain decisive

These are separate 500ms unsampled-throughput and instrumented-latency
processes, three repeats. Small 8-key and 1,024-key pure-write candidate cases
use inline64. Other candidate cases use a dedicated background collector;
Arc controls use their normal ownership cleanup. All writers replace the
same exact key zero. Failed conditional proposals, including their private
native cleanup, are paid before a successful logical write is counted.

Completed writer rate uses the interval from before the coordinator start
barrier through final drain, validation and Domain destruction. Process CPU
includes all workers and the harness. In this concurrent harness, initial
construction precedes the lifecycle interval and is included in process
wall/CPU; this differs from the fixed-count harness's initialization-inclusive
lifecycle definition. Both definitions are explicit in their receipts.

| Workload | Backend | Writer-window k/s | Completed writer k/s | Reader M/s | Process CPU s |
| --- | --- | --- | --- | --- | --- |
| 8 keys, 4096B, 0R/1W | Trace | 1771.102 [1650.160, 1796.536] | 1759.663 [1636.432, 1788.157] | 0.000 [0.000, 0.000] | 0.532 [0.532, 0.535] |
| 8 keys, 4096B, 0R/1W | Edge | 1905.764 [1798.353, 1948.282] | 1896.635 [1788.195, 1937.564] | 0.000 [0.000, 0.000] | 0.533 [0.533, 0.534] |
| 8 keys, 4096B, 0R/1W | ArcSwap | 2387.860 [2263.833, 2406.950] | 2376.563 [2249.126, 2395.017] | 0.000 [0.000, 0.000] | 0.532 [0.531, 0.532] |
| 8 keys, 4096B, 0R/1W | RwLock + Arc | 3072.821 [2990.516, 3141.660] | 3056.696 [2977.152, 3122.146] | 0.000 [0.000, 0.000] | 0.531 [0.531, 0.532] |
| 1024 keys, 64B, 0R/1W | Trace | 88.077 [84.233, 89.389] | 87.655 [83.839, 88.965] | 0.000 [0.000, 0.000] | 0.533 [0.529, 0.534] |
| 1024 keys, 64B, 0R/1W | Edge | 81.403 [77.912, 87.469] | 80.826 [77.320, 87.052] | 0.000 [0.000, 0.000] | 0.522 [0.515, 0.533] |
| 1024 keys, 64B, 0R/1W | ArcSwap | 41.638 [40.133, 41.841] | 41.429 [39.921, 41.658] | 0.000 [0.000, 0.000] | 0.531 [0.530, 0.533] |
| 1024 keys, 64B, 0R/1W | RwLock + Arc | 40.083 [39.690, 41.276] | 39.799 [39.327, 41.085] | 0.000 [0.000, 0.000] | 0.533 [0.517, 0.548] |
| 1024 keys, 64B, 3R/1W | Trace | 71.221 [70.289, 78.243] | 70.148 [68.364, 76.744] | 28.979 [23.738, 29.469] | 2.140 [2.124, 2.142] |
| 1024 keys, 64B, 3R/1W | Edge | 75.518 [73.728, 81.937] | 74.605 [72.764, 80.617] | 30.033 [13.968, 30.809] | 2.072 [2.069, 2.079] |
| 1024 keys, 64B, 3R/1W | ArcSwap | 40.026 [38.781, 41.683] | 39.594 [38.321, 41.300] | 10.536 [10.531, 11.058] | 2.033 [2.030, 2.034] |
| 1024 keys, 64B, 3R/1W | RwLock + Arc | 29.163 [28.473, 32.273] | 28.798 [28.158, 31.959] | 5.850 [5.558, 5.934] | 1.762 [1.724, 1.815] |
| 16384 keys, 64B, 3R/1W | Trace | 4.853 [4.310, 4.973] | 4.783 [4.253, 4.915] | 7.641 [7.572, 8.553] | 2.490 [2.475, 2.496] |
| 16384 keys, 64B, 3R/1W | Edge | 4.368 [4.299, 4.732] | 4.233 [4.213, 4.667] | 8.638 [8.252, 9.192] | 2.140 [2.134, 2.173] |
| 16384 keys, 64B, 3R/1W | ArcSwap | 2.588 [2.227, 2.679] | 2.547 [2.201, 2.648] | 8.217 [8.167, 8.528] | 2.056 [2.051, 2.058] |
| 16384 keys, 64B, 3R/1W | RwLock + Arc | 2.160 [1.365, 2.478] | 2.138 [1.344, 2.454] | 5.458 [4.694, 5.995] | 1.965 [1.720, 2.019] |
| 64 keys, 64B, 3R/4W | Trace | 374.344 [343.912, 399.638] | 305.173 [215.018, 354.086] | 25.718 [22.917, 28.502] | 3.786 [3.780, 3.954] |
| 64 keys, 64B, 3R/4W | Edge | 390.379 [319.401, 392.567] | 284.402 [243.539, 314.948] | 23.925 [22.649, 25.551] | 3.858 [3.775, 3.918] |
| 64 keys, 64B, 3R/4W | ArcSwap | 102.476 [97.870, 107.631] | 100.886 [96.322, 105.256] | 11.231 [11.195, 12.020] | 3.523 [3.514, 3.524] |
| 64 keys, 64B, 3R/4W | RwLock + Arc | 98.942 [94.704, 108.156] | 97.243 [92.482, 103.197] | 2.556 [2.523, 2.593] | 2.241 [2.208, 2.271] |
| 1024 keys, 64B, 3R/4W | Trace | 52.801 [51.269, 54.636] | 51.332 [50.460, 53.612] | 32.765 [32.469, 32.908] | 3.640 [3.638, 3.649] |
| 1024 keys, 64B, 3R/4W | Edge | 49.200 [47.456, 50.523] | 48.372 [46.607, 48.443] | 30.660 [30.415, 33.673] | 3.586 [3.566, 3.587] |
| 1024 keys, 64B, 3R/4W | ArcSwap | 15.985 [15.699, 17.787] | 15.721 [15.442, 17.442] | 11.176 [10.817, 11.239] | 3.538 [3.536, 3.543] |
| 1024 keys, 64B, 3R/4W | RwLock + Arc | 14.687 [13.399, 15.067] | 14.439 [13.181, 14.809] | 4.983 [3.850, 5.188] | 2.970 [2.699, 3.019] |

The small 8-key Edge result improves over Trace but still loses to ArcSwap
and RwLock. At 1,024 keys with one writer and no readers, Edge regresses from
87.655k/s to 80.826k/s completed writes even though both candidates beat the
Arc controls. At 1,024 keys with three readers, Edge has a favorable completed
writer median, 74.605k/s versus 70.148k/s, with overlapping ranges and a reader
throughput low run of 13.968M/s. These are conditional results.

At **16,384 keys / 3R1W**, online collection elapsed time falls from
**380.521ms [379.441, 382.615]** to **4.972ms [3.534, 5.490]**. Process CPU
falls from 2.490s to 2.140s. Nevertheless completed writer median falls from
**4.783k/s** to **4.233k/s**. Reader throughput median rises, but the separate
latency process shows a reader-tail reversal below. Eliminating the collector
scan has not eliminated O(N) publication rebuilding, allocation or scheduling
interactions on the complete path.

### A writer-window gain can reverse after final retirement

At **64 keys / 3R4W**, Edge's writer-window median is 390.379k/s versus Trace
374.344k/s. After final completion is charged, Edge is **284.402k/s** versus
Trace **305.173k/s**. Candidate lifecycle medians are 655.928ms and 614.418ms,
respectively, although the nominal worker window is 500ms. This is a direct
example of why individual writer throughput cannot replace lifecycle rate.

At **1,024 keys / 3R4W**, Edge also regresses: 48.372k/s versus 51.332k/s
completed writes. Median failed proposals per successful write are 2.486
for Edge, 2.436 for Trace, 1.264 for ArcSwap and 1.353 for RwLock. These are
medians of per-run ratios, not ratios of separately aggregated counts.
Removing an explicit writer lock does not remove shared-CAS contention or
wasted private proposals.

### Separate latency passes: actual pressures and all reversals

Writes are sampled on every successful logical operation, including retries
and inline collection. Point reads are sampled 1/64. These rates come from
the separate instrumented process and must accompany its quantiles. Values
below are **microseconds**, preserving nanosecond precision to three decimals.
A dash means there were no reader operations, not zero latency.

| Workload | Backend | Latency-pass writer k/s | Writer P99 μs | Writer P99.9 μs | Reader P99.9 μs |
| --- | --- | --- | --- | --- | --- |
| 8 keys, 4096B, 0R/1W | Trace | 1572.047 [1546.518, 1589.175] | 7.256 [7.212, 7.343] | 29.459 [26.138, 29.749] | — |
| 8 keys, 4096B, 0R/1W | Edge | 1603.558 [1556.050, 1605.138] | 8.572 [8.413, 8.599] | 30.019 [29.114, 30.531] | — |
| 8 keys, 4096B, 0R/1W | ArcSwap | 2070.655 [2038.526, 2101.495] | 0.568 [0.565, 0.573] | 18.372 [16.670, 19.642] | — |
| 8 keys, 4096B, 0R/1W | RwLock + Arc | 2635.864 [2506.227, 2659.700] | 0.438 [0.427, 0.458] | 10.017 [9.851, 10.167] | — |
| 1024 keys, 64B, 0R/1W | Trace | 82.357 [79.569, 82.780] | 72.760 [68.326, 74.147] | 247.019 [193.287, 269.723] | — |
| 1024 keys, 64B, 0R/1W | Edge | 80.261 [79.571, 83.023] | 68.215 [65.011, 68.403] | 196.700 [183.050, 221.134] | — |
| 1024 keys, 64B, 0R/1W | ArcSwap | 40.461 [36.618, 41.299] | 100.234 [95.195, 178.742] | 317.561 [302.532, 720.499] | — |
| 1024 keys, 64B, 0R/1W | RwLock + Arc | 40.279 [40.182, 41.360] | 90.647 [87.920, 97.232] | 278.512 [239.732, 289.237] | — |
| 1024 keys, 64B, 3R/1W | Trace | 73.757 [73.151, 78.399] | 54.050 [44.974, 62.418] | 219.413 [195.846, 359.573] | 1.043 [1.038, 1.090] |
| 1024 keys, 64B, 3R/1W | Edge | 72.227 [71.883, 75.940] | 46.542 [45.387, 58.567] | 189.613 [143.175, 242.920] | 1.003 [0.979, 1.015] |
| 1024 keys, 64B, 3R/1W | ArcSwap | 41.052 [41.012, 41.656] | 61.782 [58.851, 62.153] | 215.049 [206.182, 239.488] | 8.612 [2.895, 10.197] |
| 1024 keys, 64B, 3R/1W | RwLock + Arc | 28.814 [24.820, 31.578] | 159.877 [138.514, 285.286] | 567.592 [413.227, 2532.317] | 28.359 [26.218, 30.721] |
| 16384 keys, 64B, 3R/1W | Trace | 4.431 [4.221, 4.923] | 726.540 [455.158, 1096.608] | 1460.982 [754.562, 2728.093] | 1.859 [1.785, 2.007] |
| 16384 keys, 64B, 3R/1W | Edge | 4.599 [4.137, 4.719] | 512.947 [440.771, 1361.167] | 2258.862 [1491.802, 4588.683] | 8.172 [2.128, 9.749] |
| 16384 keys, 64B, 3R/1W | ArcSwap | 2.455 [2.290, 2.578] | 804.984 [692.468, 1582.460] | 1958.961 [951.837, 3981.040] | 4.723 [1.950, 9.350] |
| 16384 keys, 64B, 3R/1W | RwLock + Arc | 2.069 [1.715, 2.310] | 1873.192 [1486.102, 3720.310] | 6930.821 [3043.022, 7560.632] | 20.735 [18.424, 27.082] |
| 64 keys, 64B, 3R/4W | Trace | 405.674 [405.117, 411.424] | 62.354 [61.257, 63.998] | 181.717 [168.794, 195.060] | 2.335 [1.883, 2.361] |
| 64 keys, 64B, 3R/4W | Edge | 377.695 [342.374, 380.293] | 62.096 [60.727, 79.179] | 240.213 [206.890, 264.762] | 2.510 [2.084, 2.638] |
| 64 keys, 64B, 3R/4W | ArcSwap | 99.691 [99.084, 102.916] | 436.033 [425.553, 469.953] | 919.422 [844.450, 1024.381] | 4.773 [2.934, 5.379] |
| 64 keys, 64B, 3R/4W | RwLock + Arc | 93.141 [91.566, 94.921] | 404.867 [403.149, 408.831] | 823.180 [817.630, 829.839] | 96.089 [87.785, 107.971] |
| 1024 keys, 64B, 3R/4W | Trace | 54.153 [53.004, 54.247] | 1267.219 [1156.396, 1330.940] | 4510.168 [4278.249, 4875.146] | 1.447 [1.312, 1.624] |
| 1024 keys, 64B, 3R/4W | Edge | 51.538 [50.114, 51.681] | 1263.142 [1231.588, 1268.841] | 4367.967 [4270.788, 4700.971] | 1.680 [1.503, 1.935] |
| 1024 keys, 64B, 3R/4W | ArcSwap | 16.330 [15.165, 16.710] | 3694.676 [3308.391, 3746.101] | 11373.525 [10847.752, 12041.923] | 3.049 [2.314, 3.207] |
| 1024 keys, 64B, 3R/4W | RwLock + Arc | 14.747 [14.418, 14.972] | 2137.796 [2078.055, 2342.632] | 3854.327 [3608.926, 4554.650] | 45.596 [44.158, 57.041] |

At eight keys Edge writer P99 is **8.572μs**, versus Trace **7.256μs**,
ArcSwap **0.568μs** and RwLock **0.438μs**. Its modest writer-throughput gain
over Trace does not remove the batch-tail penalty. At 64 keys/four writers,
Edge writer P99.9 is **240.213μs** versus Trace **181.717μs**; Edge's entire
three-run range is above Trace's range in this observation.

At 16,384 keys/one writer/three readers, Edge reader P99.9 is **8.172μs
[2.128, 9.749]**, versus Trace **1.859μs [1.785, 2.007]**. These ranges are
disjoint in the three runs, despite the large collector-time reduction.
Latency-pass writer medians are 4.599k/s and 4.431k/s, so this remains an
observed saturated-workload reversal, not a controlled fixed-arrival-rate
causal estimate. Hash seed, placement and shared-guest scheduling also vary.

The minimum nonempty reader sample count is **19,836**, and the minimum writer
sample count is only **864**. At that size the reported writer P99.9 is near
the largest observed operation, not a well-resolved rare-event estimate.
Per-run samples were not retained. The audit verifies quantile monotonicity,
original-output hashes and repeated-run aggregation; it cannot reconstruct
individual quantiles independently from a raw latency sample stream. No SLO
or statistically stable tail superiority is claimed.

### Reclamation cost and completion tails are not hidden

These are throughput-pass observations for every candidate condition.
`Collect` is elapsed time spent in online calls, not thread CPU. Final drain
and Domain drop are separate, with both included in lifecycle completion.
Pending views are before-pass collector observations and exclude an uncut
chain still growing between scans.

| Workload | Backend | Collect ms | Final drain ms | Domain drop ms | Lifecycle ms | Max observed pending views |
| --- | --- | --- | --- | --- | --- | --- |
| 8 keys, 4096B, 0R/1W | Trace | 147.505 [146.341, 150.917] | 0.001 [0.001, 0.015] | 0.001 [0.001, 0.003] | 503.260 [502.345, 504.551] | 64 [64, 64] |
| 8 keys, 4096B, 0R/1W | Edge | 150.106 [148.359, 153.968] | 0.000 [0.000, 0.000] | 0.002 [0.001, 0.002] | 502.767 [502.482, 502.889] | 64 [64, 64] |
| 1024 keys, 64B, 0R/1W | Trace | 29.329 [29.251, 29.662] | 0.028 [0.026, 0.030] | 0.033 [0.032, 0.034] | 502.488 [502.488, 502.518] | 64 [64, 64] |
| 1024 keys, 64B, 0R/1W | Edge | 11.613 [11.123, 12.417] | 0.008 [0.000, 0.011] | 0.086 [0.059, 0.283] | 503.599 [502.505, 503.877] | 64 [64, 64] |
| 1024 keys, 64B, 3R/1W | Trace | 171.369 [165.119, 176.841] | 0.033 [0.024, 0.035] | 0.161 [0.038, 0.264] | 510.167 [507.729, 514.189] | 221 [152, 245] |
| 1024 keys, 64B, 3R/1W | Edge | 114.379 [106.004, 117.110] | 0.000 [0.000, 0.000] | 0.062 [0.048, 0.074] | 506.843 [506.129, 508.282] | 77 [51, 80] |
| 16384 keys, 64B, 3R/1W | Trace | 380.521 [379.441, 382.615] | 0.442 [0.432, 0.726] | 0.813 [0.583, 0.901] | 507.864 [507.851, 508.509] | 10 [9, 12] |
| 16384 keys, 64B, 3R/1W | Edge | 4.972 [3.534, 5.490] | 0.002 [0.000, 0.003] | 1.817 [1.805, 2.588] | 510.282 [507.402, 520.309] | 13 [4, 14] |
| 64 keys, 64B, 3R/4W | Trace | 542.586 [540.172, 577.268] | 61.009 [12.234, 215.798] | 0.006 [0.006, 0.007] | 614.418 [564.472, 803.060] | 69996 [63660, 70633] |
| 64 keys, 64B, 3R/4W | Edge | 568.252 [563.064, 583.860] | 75.274 [49.195, 90.241] | 0.308 [0.165, 0.643] | 655.928 [623.696, 687.141] | 75101 [72407, 78611] |
| 1024 keys, 64B, 3R/4W | Trace | 154.156 [146.939, 158.853] | 0.038 [0.035, 0.092] | 0.051 [0.047, 0.068] | 510.635 [508.918, 516.166] | 212 [150, 312] |
| 1024 keys, 64B, 3R/4W | Edge | 107.386 [75.707, 130.156] | 0.007 [0.001, 0.013] | 0.118 [0.080, 0.158] | 509.792 [508.636, 522.951] | 225 [54, 392] |

The 64-key/four-writer final drain is **75.274ms [49.195, 90.241]** for
Edge and **61.009ms [12.234, 215.798]** for Trace. Edge observes a median
75,101 pending views; Trace 69,996. The very slow Trace repetition is retained.
These queues and service tails constrain both algorithms, even where their
writer/read medians beat the Arc controls.

For the 16,384-key mixed case, whole-process wall medians are 614.001ms for
Edge and 603.033ms for Trace, above their approximately 510ms lifecycle
intervals because construction and reporting are outside that interval.
The fixed-count table separately charges initialization from the beginning.
No conclusion here depends on charging initialization to one variant while
excluding it from the other.

The concurrent harness does not expose the new owner-index/death-work
counters; those are audited in the separate fixed-count harness. It would
be invalid to use sequential counts as measured concurrent metadata costs.
Likewise, baseline auxiliary no-op collector fields are not evidence that
Arc publication has zero ownership or destruction cost: its normal reader
and writer paths pay that work.

## What this step establishes

The executable proof permits death candidates to skip current-support
marking without a numeric object generation or a registry lock. That step
is verified by source review, actual machine code, native identities,
mathematically checked metadata accounting and real complete paths. It is
more than a scalar synchronization probe.

The measurements also identify its remaining costs. Owners still enter an
index, blocked deaths are repeatedly revisited, historical membership depends
on collision-fibre length, metadata directories are rebuilt during publication,
and conflicting writers discard expensive proposals. The repeated blocked
membership work and owner-index transfer are properties of this construction;
these measurements do not prove them mathematically compulsory. A subsequent
ownership partition must account for any work it removes or relocates while
keeping the same native support, publication semantics and final destruction.

The strong counter reduction with a weaker complete-path result is itself
useful evidence. Optimizing the collector in isolation cannot establish a
hardware advantage for an engine whose publication/lookup/allocation path
still determines completion and tails. Both the successful large-map sparse
cases and the collision, small-map, full-replacement and concurrent reversals
remain part of the research record.

Scope remains exploratory: three repeats, shared x86_64 guest, unavailable
PMU and unverified physical isolation/topology. Four-variant concurrent order
is rotated across only three of four positions; fixed two-variant order is
balanced in aggregate with a 2:1 split per individual condition. RandomState
seeds and allocator placement differ. No cache-coherence, retired-instruction,
weak-memory correctness or general engine-latency conclusion is inferred from
these timing samples alone.

Primary data: `results/edge/{receipt.json,runs.csv,summary.csv}` and
`results/edge-concurrent/{receipt.json,runs.csv,summary.csv}`. Complete numeric
recomputation and per-run-derived metrics: `results/c3-audit.json`; reproducible
audit: `scripts/audit_edge.py`. The full source and original evidence remain
pinned to their recorded commits.
