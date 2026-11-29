# C4 ownership partition: complete-path measurement audit

## Verdict

C4 removes the persistent birth-owner inventory and collector owner index in
this executable family. Exact accounting confirms zero owner-index arrivals
in Partition, while the held and current native objects remain the same as
in Trace and Edge. That is a genuine structural change in ownership work;
it is not evidence that native storage or publication cost disappears.

The complete-path performance result is mixed. Relative to Trace, Partition
has a higher median completed writer rate in three of the six concurrent
conditions and a lower median in the other three. At 64 keys with three
readers and four conflicting writers, its completed rate is 362.518k/s,
versus Trace 286.418k/s and Edge 261.004k/s. Reader throughput and writer
P99.9 nevertheless regress in that condition. At 1024 keys with three readers
and one writer, collection wall time falls while completed writer rate
falls from 74.069k/s to 64.296k/s.

The fixed-count heavy-collision/held-Root counterexample survives removal of
the owner index. At 16,384 keys, Partition's initialization-inclusive lifecycle
is 554.994ms [554.432, 633.430], versus Trace 364.103ms [338.410, 375.769].
All three Partition runs are slower than all three Trace runs. Its exact
historical-support checks remain expensive on a legal constant-hash fibre.
The data support an optional algorithmic tradeoff and a concrete removal of
one representation cost, not a universal hardware advantage.

## Evidence identity and audit scope

Canonical C4 implementation freeze:
[d48efac4d9cd8680fefe8e925ee2285ef158db4e](https://github.com/nazozero/nazo-state/commit/d48efac4d9cd8680fefe8e925ee2285ef158db4e).
The fixed-count receipt records run HEAD
[788f2c587357c3a50db4fd7ca2322d5f4e1a2538](https://github.com/nazozero/nazo-state/commit/788f2c587357c3a50db4fd7ca2322d5f4e1a2538),
which includes pre-run gates. The concurrent receipt records
[60ead124fec55976731a45b2a0e3c65244dca29c](https://github.com/nazozero/nazo-state/commit/60ead124fec55976731a45b2a0e3c65244dca29c),
which saved the fixed-count data. **All 25 bound source-file SHA-256 values
are identical between the campaigns.** Each hash is checked against its own
historical Git commit, independently of the current working tree.

Primary evidence is [fixed-count raw data](../results/partition/runs.csv),
[fixed-count receipt](../results/partition/receipt.json),
[concurrent raw data](../results/partition-concurrent/runs.csv), and
[concurrent receipt](../results/partition-concurrent/receipt.json).
The reproducible arithmetic audit is [audit_partition.py](../scripts/audit_partition.py);
its complete machine-readable result is [c4-audit.json](../results/c4-audit.json).
No timings were rerun and no original raw data or receipts were modified.

- Fixed-count: **108 processes, 108 raw rows, 36 summary rows**, 21.475535s.
- Concurrent: **180 processes, 540 raw role rows, 180 summary rows**, 99.117274s.
- All process statuses, recorded semantic checks and affinity checks pass.
- Every group has exactly repeats 0, 1 and 2. All **5,076 fixed-count** and
  **13,020 concurrent** nonempty summary cells are recomputed, together with
  **1,560 deliberately empty latency cells**.
- Every emitted Rust compact-JSON stdout is reconstructed byte for byte from
  the raw CSV. All **288 stdout hashes**, both raw/summary hash pairs and
  all six saved executable hashes match their receipts.
- All **108 fixed-count mathematical checksums**, exact construction/drop
  counts, per-identity-drop flags and metadata formulas pass.
- All **108 concurrent candidate runs** reclaim exactly one published view
  and one replaced native object per successful measured write. Final
  pending views are zero. All **36 inline64 runs** have exactly one online
  collection per 64 successful writes.
- Actual recorded order is checked independently: each fixed-count variant
  occupies all three positions once for each condition. The concurrent
  five-variant experiment occupies three distinct positions per variant
  across three rounds, **not all five positions**. Conditions were seeded
  before timing; this is incomplete positional balancing, not full randomization.

This author also wrote the measurement harness. The present work is a
separate mathematical, numeric and evidence-binding audit, not an independent
second-author unsafe-code review. The separate source/ownership reviews are
recorded in [PARTITION_REVIEW.md](../theory/PARTITION_REVIEW.md) and
[C3_MEASUREMENT_REVIEW.md](C3_MEASUREMENT_REVIEW.md).
Root's actual optimized-binary gate is
[c4-assembly-audit.json](../results/c4-assembly-audit.json).
Those source gates are not replaced by numeric agreement.

| Saved executable | SHA-256 |
| --- | --- |
| Fixed edge_release | ad504eaebe98307c29acba12304f2b92de35eaf9688b9ce1a62bfacbff3ff396 |
| Fixed partition_release | fe90925418cef5015ddf4df50be445a293d3a8c85473023a8e52db4907dccd1c |
| Fixed trace_release | b889d692f1411b8677aa25ecc40cfd67702cb80e436fe25b5ac5514bf33e419c |
| Concurrent edge | 1ac3bf0737fcbd5720e64353b5afc2d8ce1c22a8d67badb0fffe8100c9da7b7b |
| Concurrent partition | 31945198e2ecd4b1133357c6d6e858a98119e07674d72a213cc719a8ac06ba80 |
| Concurrent release | c911a8053326939f3bcacbb8f562c77c246c2c3e0e6c0a95ccdbcaba9e3444cb |

All three candidate builds use Release narrowing/return with the SC
announcement retained. Trace is the marking predecessor, Edge uses death
support plus an owner index, and Partition uses direct ownership on the
current support and one-shot death partition. ArcSwap 1.9.5 and RwLock + Arc
remain the strong controls for matching point-query rights and conditional
partial publication. Rust is 1.100.0, Edition 2024, LLVM 23.1.5.

## 1. Fixed-count: initialization and final native destruction stay in the result

Every payload owns 4096 initialized bytes and is non-Clone. Sparse cases
make 2048 successful single-key replacements. Full cases make 64 commits,
each replacing all 64 entries, for 4096 native mutations. Sparse key order
is (op * 104729) mod N. The odd stride visits a permutation for these
power-of-two map sizes; constant hashes do not collapse distinct keys under Eq.

One initial Root or one initial Entry remains held across the updates.
Every commit is followed by a real current get, old-permission validation
and periodic inline collection at batch 64. The harness checks exact native
identity, version, initialized payload bytes and final unique key coverage.
Borrowed atomic construction/destruction counters and per-ID destruction
ledgers are charged equally in all three variants, without a per-payload Arc.
These are instrumented complete native paths, not uninstrumented production
throughput estimates. Black-box barriers and actual optimized-code review
prevent the old private-scalar benchmark failure from being assumed away.

**Fixed lifecycle** begins before native/map construction and ends after
held-guard release, final collection, current-map verification, Domain drop
and the completed per-identity ledger check. **Post-setup** subtracts only
initialization and retains the full completion tail. Common diagnostic array
allocation is outside that clock but remains in process wall/CPU. Existing
Domain initialization pays O(N²) duplicate-key validation; full replacement
also pays existing per-change staging/private-birth filtering, including its
O(N²) work. Neither cost was bypassed for this comparison.

Every number below is **median [minimum, maximum] over three runs**. Ranges
are not confidence intervals. Short declared cases were retained rather
than extended after seeing their results. Medians of components need not
sum to the median total, because they can come from different runs.

### Complete lifecycle, including initialization, milliseconds

| Condition / held rights | Trace | Edge | Partition |
| --- | --- | --- | --- |
| 64 sparse / Entry | 2.210 [2.162, 2.645] | 2.567 [2.363, 3.127] | 2.403 [2.402, 2.680] |
| 64 sparse / Root | 3.165 [2.725, 3.195] | 3.023 [2.788, 3.444] | 2.541 [2.486, 3.533] |
| 1024 sparse / Entry | 29.727 [23.507, 31.288] | 26.279 [25.013, 26.811] | 24.675 [24.585, 26.439] |
| 1024 sparse / Root | 28.707 [27.537, 29.335] | 29.345 [28.165, 29.716] | 28.203 [28.017, 29.666] |
| 16384 sparse / Entry | 650.955 [615.830, 748.749] | 666.375 [590.614, 744.223] | 646.157 [640.044, 665.092] |
| 16384 sparse / Root | 620.468 [613.127, 662.335] | 645.738 [627.850, 712.801] | 645.936 [645.786, 675.429] |
| 1024 collision / Entry | 10.709 [10.020, 12.627] | 13.746 [12.872, 15.136] | 12.319 [10.397, 12.889] |
| 1024 collision / Root | 18.570 [14.526, 43.978] | 29.035 [25.487, 31.570] | 30.519 [25.973, 41.890] |
| 16384 collision / Entry | 303.328 [300.374, 309.110] | 304.330 [292.487, 503.130] | 301.703 [296.971, 373.458] |
| 16384 collision / Root | 364.103 [338.410, 375.769] | 546.096 [534.305, 720.787] | 554.994 [554.432, 633.430] |
| 64 full / Entry | 5.531 [5.056, 6.211] | 6.620 [6.292, 7.240] | 5.686 [5.487, 7.957] |
| 64 full / Root | 6.192 [5.436, 8.432] | 7.533 [7.386, 8.065] | 6.927 [6.164, 8.256] |

### Post-setup through all completion work, milliseconds

| Condition / held rights | Trace | Edge | Partition |
| --- | --- | --- | --- |
| 64 sparse / Entry | 2.114 [2.060, 2.545] | 2.445 [2.258, 3.030] | 2.302 [2.227, 2.579] |
| 64 sparse / Root | 2.980 [2.605, 3.020] | 2.917 [2.685, 3.321] | 2.445 [2.359, 3.299] |
| 1024 sparse / Entry | 28.225 [22.180, 29.858] | 24.448 [23.675, 25.388] | 23.323 [23.251, 24.966] |
| 1024 sparse / Root | 26.990 [25.988, 27.054] | 27.767 [26.200, 27.773] | 26.693 [26.537, 28.109] |
| 16384 sparse / Entry | 505.679 [488.264, 646.742] | 555.288 [484.418, 634.657] | 525.106 [522.937, 533.561] |
| 16384 sparse / Root | 505.949 [502.575, 543.861] | 523.153 [498.947, 601.074] | 527.241 [523.010, 542.994] |
| 1024 collision / Entry | 9.171 [8.125, 10.850] | 11.765 [11.465, 13.437] | 10.972 [8.985, 11.116] |
| 1024 collision / Root | 17.051 [12.775, 41.562] | 27.517 [23.662, 29.499] | 29.257 [24.231, 39.344] |
| 16384 collision / Entry | 185.231 [181.203, 189.315] | 181.747 [173.953, 214.772] | 181.584 [178.969, 251.132] |
| 16384 collision / Root | 219.870 [214.925, 247.989] | 429.521 [414.066, 588.867] | 437.574 [419.032, 500.856] |
| 64 full / Entry | 5.428 [4.955, 5.898] | 6.516 [6.187, 7.038] | 5.592 [5.338, 7.820] |
| 64 full / Root | 6.075 [5.312, 8.308] | 7.269 [7.237, 7.830] | 6.820 [6.047, 8.028] |

Partition improves the 1024-key ordinary-hash Entry median relative to
both predecessors, but Trace's range includes a faster run. Ordinary-hash
16,384-key Root goes the other direction: lifecycle medians are Trace
620.468ms, Edge 645.738ms and Partition 645.936ms. The marked-support step
is absent from Edge and Partition, yet metadata copying, lookup, native
allocation and the remaining ownership work still determine complete time.

The 64-key full-replacement lifecycle medians are also slower than Trace:
Entry 5.531/6.620/5.686ms and Root 6.192/7.533/6.927ms for
Trace/Edge/Partition. Partition recovers part of Edge's overhead, while the
sparse-death mechanism does not become a universal full-replacement gain.
The broad ranges of these few-millisecond cases remain visible.

### Held-phase collection wall time, milliseconds

This interval sums the actual collection calls while the old permission is
held. It excludes the final release/drain, which remains in both complete
intervals above. It measures elapsed time, not collector-only CPU.

| Condition / held rights | Trace | Edge | Partition |
| --- | --- | --- | --- |
| 64 sparse / Entry | 0.350 [0.321, 0.428] | 0.455 [0.401, 0.479] | 0.317 [0.282, 0.522] |
| 64 sparse / Root | 0.448 [0.430, 0.836] | 0.420 [0.416, 0.528] | 0.374 [0.288, 0.411] |
| 1024 sparse / Entry | 1.539 [1.491, 2.062] | 0.878 [0.835, 0.981] | 0.488 [0.434, 0.644] |
| 1024 sparse / Root | 2.415 [2.306, 3.037] | 1.221 [1.057, 1.237] | 0.981 [0.876, 1.035] |
| 16384 sparse / Entry | 21.347 [17.808, 46.386] | 4.588 [3.380, 5.456] | 3.132 [2.633, 3.759] |
| 16384 sparse / Root | 23.822 [21.288, 24.172] | 3.900 [3.696, 5.399] | 3.257 [2.902, 3.352] |
| 1024 collision / Entry | 1.353 [1.120, 1.553] | 0.896 [0.867, 0.949] | 0.530 [0.378, 0.564] |
| 1024 collision / Root | 2.875 [2.453, 4.484] | 12.845 [10.971, 13.008] | 15.950 [11.279, 18.431] |
| 16384 collision / Entry | 19.492 [17.165, 21.184] | 5.542 [3.952, 5.741] | 1.871 [1.673, 10.325] |
| 16384 collision / Root | 22.451 [20.634, 43.994] | 211.891 [196.373, 289.035] | 206.439 [193.598, 221.192] |
| 64 full / Entry | 0.608 [0.526, 0.653] | 1.087 [0.910, 1.233] | 0.497 [0.444, 0.753] |
| 64 full / Root | 0.499 [0.420, 0.739] | 1.047 [0.755, 1.266] | 0.630 [0.595, 1.029] |

The heavy-collision/Root cost is not fixed by deleting the owner index.
At 16,384 keys, held collection medians are **22.451ms Trace, 211.891ms Edge
and 206.439ms Partition**. Partition's post-setup time is 437.574ms versus
Trace 219.870ms; its complete lifecycle is 1.524 times Trace's median.
Whole-process CPU is 564.634ms versus 372.043ms. The counterexample remains
after final destruction and initialization are charged.

With an ordinary hash at the same size and rights, held collection medians
are **23.822ms, 3.900ms and 3.257ms**. The same historical-query count
therefore does not imply the same cost: each legal constant-hash fibre may
require many exact pointer comparisons. Queries count membership requests,
not their internal collision-fibre work. A bound for usual hash distribution
must not be promoted to a worst-case historical-support bound.

Deleting the index also does not promise a shorter Domain destructor.
In ordinary-hash 16,384-key Root, final drain medians are
1.216/1.706/0.852ms, while Domain-drop medians are
2.636/3.452/4.716ms for Trace/Edge/Partition. All are included. See the
completion-tail appendix for every fixed condition.

## 2. Equal native support; intentionally different metadata counter scopes

Let N be the current map size, U the total number of published native
replacements, R the number of private births directly owned by the final
current View in the two inventory controls, and H the old native identities
still protected by the held permission. R is 1 for sparse replacement and N
for full replacement. In every variant, native live support after held-phase
collection is exactly **N + H**, after old-guard release/final collection it
is exactly **N**, and after Domain destruction it is zero. Every constructed
identity is destroyed exactly once. These equal physical-object counts are
the comparable memory claim.

Trace and Edge report held retained_objects = N + H - R and final
retained_objects = N - R; those counters represent their collector-owned
inventories. Partition reports held retained_objects = H and final zero,
because that field now counts pending deaths only. Current native support
still exists. A comparison of zero versus N-1 would be a scope error, not a
memory saving. For concurrent runs the similarly named maximum retained
entry counter inherits this same distinction.

For a held initial Root, H is min(N, 2048) in sparse cases and N in full
replacement. For an Entry it is one. The following counts are the same in
all variants and all repeats; the maximum is sampled at each successful
commit in this sequential schedule, before a scheduled collection.

| Condition | Current objects N | Protected old H | Held native live N+H | Maximum before collection | Constructed = destroyed |
| --- | --- | --- | --- | --- | --- |
| 64 sparse / Entry | 64 | 1 | 65 | 129 | 2112 |
| 64 sparse / Root | 64 | 64 | 128 | 192 | 2112 |
| 1024 sparse / Entry | 1024 | 1 | 1025 | 1089 | 3072 |
| 1024 sparse / Root | 1024 | 1024 | 2048 | 2112 | 3072 |
| 16384 sparse / Entry | 16384 | 1 | 16385 | 16449 | 18432 |
| 16384 sparse / Root | 16384 | 2048 | 18432 | 18432 | 18432 |
| 64 full / Entry | 64 | 1 | 65 | 4160 | 4160 |
| 64 full / Root | 64 | 64 | 128 | 4160 | 4160 |

Collision conditions have the same identity counts as their matching
ordinary-hash conditions. At 16,384 keys, Entry retains 16,385 native
objects after held collection and Root retains 18,432. Removing the owner
index does not lower those permission-imposed support sets.

For sparse collection pass p, H_p = min(N, 64p) for a Root and H_p = 1 for
an Entry. Edge and Partition revisit blocked deaths, giving held-phase death
examinations U + sum(H_(p-1)); final collection adds H. These are exact work
formulas for this implementation and trace, not a theorem requiring repeated
retests in every possible algorithm. They are checked independently against
every fixed raw row.

| Condition | Trace marked support sum | Edge = Partition death examinations | Edge = Partition historical queries | Edge index arrivals | Partition index arrivals | Edge max index before deaths |
| --- | --- | --- | --- | --- | --- | --- |
| 64 sparse / Entry | 2144 | 2080 | 0 | 2111 | 0 | 128 |
| 64 sparse / Root | 4160 | 4096 | 4032 | 2111 | 0 | 127 |
| 1024 sparse / Entry | 33824 | 2080 | 0 | 3071 | 0 | 1088 |
| 1024 sparse / Root | 58880 | 27136 | 26112 | 3071 | 0 | 2047 |
| 16384 sparse / Entry | 540704 | 2080 | 0 | 18431 | 0 | 16448 |
| 16384 sparse / Root | 574464 | 35840 | 33792 | 18431 | 0 | 18431 |
| 64 full / Entry | 129 | 4097 | 0 | 4096 | 0 | 4096 |
| 64 full / Root | 192 | 4160 | 4096 | 4096 | 0 | 4032 |

At 16,384 keys/Entry, Trace marks 540,704 support identities across passes;
Edge and Partition examine 2,080 deaths. Edge still receives 18,431 index
arrivals, while Partition receives zero. At Root, both death mechanisms
perform 33,792 historical membership queries and 35,840 total death
examinations. Partition's zero index-arrival/max-index fields are verified
under a separate feature label, not obtained by subtracting reclaimed
objects from zero and wrapping the counter.

Edge's held initial Root delays initial owner arrival: only 2,047 owners
are indexed at the end of the 16,384-key sparse held phase, then releasing
that Root makes the index reach 18,431 before deaths are removed. Partition
has no such persistent inventory or arrival stream. It still stores the
current support and the necessary unconsumed/pending death ownership.

The counters are not interchangeable units. Trace's marked count is
per-pass unique marked-set cardinality, omitting duplicate insertion attempts
and the owner sweep. Index arrivals omit allocation/growth/cache cost;
historical queries omit binary search and collision-fibre comparisons.
Native-object observations and metadata counts are not allocator bytes,
RSS/PSS, or a continuous concurrent peak. No resident-memory reduction is
measured by this campaign.

## 3. Concurrent complete native paths: all six conditions and five variants

Every condition has an independent 500ms unsampled-throughput process and
an instrumented-latency process for each of three repeats. Two pure-write
candidate conditions use inline64 with a single writer-owned collector;
other candidates use the same background collector placement. All writers
replace exact key zero. Every failed conditional proposal and its private
native cleanup is paid before a successful logical write is counted.
The Arc controls use matching cached-hash directories, full Eq, point-query
rights and conditional publication; point reads retain only the selected
native Entry after releasing the loaded root.

**Completed writer rate** divides successful writes by the interval from
before the coordinator start barrier through final collection, validation
and Domain destruction. It conservatively includes any remaining barrier
setup wait. Initial Domain construction is outside this concurrent interval,
and is included in process wall/CPU. This differs from the initialization-
inclusive fixed-count lifecycle above: no cross-endpoint speedup is computed.
Writer-window and reader rates use each role's active elapsed interval.
The whole-process CPU is across all workers and includes setup/reporting.

### Throughput pass: all rates and process CPU

| Workload | Backend | Writer-window k/s | Completed writer k/s | Reader M/s | Whole-process CPU s |
| --- | --- | --- | --- | --- | --- |
| 8 keys, 4096B, 0R/1W | Trace | 1567.731 [1451.125, 1686.615] | 1553.942 [1439.393, 1675.338] | 0.000 [0.000, 0.000] | 0.534 [0.522, 0.540] |
| 8 keys, 4096B, 0R/1W | Edge | 1729.714 [1559.903, 1771.473] | 1717.906 [1552.165, 1761.603] | 0.000 [0.000, 0.000] | 0.534 [0.533, 0.535] |
| 8 keys, 4096B, 0R/1W | Partition | 1804.856 [686.762, 1846.114] | 1793.073 [671.533, 1829.332] | 0.000 [0.000, 0.000] | 0.521 [0.518, 0.547] |
| 8 keys, 4096B, 0R/1W | ArcSwap | 1812.955 [803.224, 2183.221] | 1804.070 [734.695, 2172.357] | 0.000 [0.000, 0.000] | 0.536 [0.534, 0.575] |
| 8 keys, 4096B, 0R/1W | RwLock + Arc | 2793.830 [2744.618, 2883.339] | 2775.335 [2730.055, 2867.334] | 0.000 [0.000, 0.000] | 0.521 [0.519, 0.536] |
| 1024 keys, 64B, 0R/1W | Trace | 76.086 [69.593, 79.117] | 75.617 [68.844, 78.665] | 0.000 [0.000, 0.000] | 0.519 [0.517, 0.536] |
| 1024 keys, 64B, 0R/1W | Edge | 77.948 [73.542, 78.616] | 77.370 [73.072, 78.144] | 0.000 [0.000, 0.000] | 0.536 [0.522, 0.539] |
| 1024 keys, 64B, 0R/1W | Partition | 73.678 [69.802, 74.310] | 73.105 [69.423, 73.869] | 0.000 [0.000, 0.000] | 0.518 [0.510, 0.520] |
| 1024 keys, 64B, 0R/1W | ArcSwap | 36.673 [35.990, 39.176] | 36.450 [35.796, 38.971] | 0.000 [0.000, 0.000] | 0.532 [0.522, 0.534] |
| 1024 keys, 64B, 0R/1W | RwLock + Arc | 37.963 [36.245, 38.567] | 37.778 [35.984, 38.350] | 0.000 [0.000, 0.000] | 0.533 [0.522, 0.534] |
| 1024 keys, 64B, 3R/1W | Trace | 76.803 [71.758, 79.844] | 74.069 [70.728, 78.896] | 28.541 [19.485, 28.934] | 2.157 [2.129, 2.167] |
| 1024 keys, 64B, 3R/1W | Edge | 70.361 [67.852, 74.775] | 69.453 [66.919, 73.844] | 29.478 [24.421, 29.616] | 2.074 [2.064, 2.079] |
| 1024 keys, 64B, 3R/1W | Partition | 65.198 [62.494, 76.427] | 64.296 [61.604, 75.364] | 29.447 [29.286, 31.622] | 2.053 [2.048, 2.071] |
| 1024 keys, 64B, 3R/1W | ArcSwap | 36.028 [11.508, 38.871] | 35.572 [11.344, 38.228] | 10.997 [10.562, 18.310] | 2.039 [2.030, 2.044] |
| 1024 keys, 64B, 3R/1W | RwLock + Arc | 28.667 [27.062, 32.878] | 28.306 [26.719, 32.563] | 5.515 [5.429, 5.781] | 1.710 [1.650, 1.774] |
| 16384 keys, 64B, 3R/1W | Trace | 4.470 [4.120, 4.696] | 4.403 [4.059, 4.630] | 7.879 [7.793, 8.037] | 2.494 [2.474, 2.494] |
| 16384 keys, 64B, 3R/1W | Edge | 4.649 [4.632, 4.828] | 4.567 [4.556, 4.754] | 8.372 [8.188, 8.515] | 2.137 [2.136, 2.144] |
| 16384 keys, 64B, 3R/1W | Partition | 4.775 [4.465, 4.859] | 4.713 [4.405, 4.786] | 8.455 [8.215, 8.531] | 2.133 [2.108, 2.181] |
| 16384 keys, 64B, 3R/1W | ArcSwap | 2.559 [2.175, 2.578] | 2.466 [2.145, 2.540] | 8.302 [4.001, 8.763] | 2.071 [2.061, 2.075] |
| 16384 keys, 64B, 3R/1W | RwLock + Arc | 2.077 [2.070, 2.142] | 2.056 [2.047, 2.098] | 5.539 [5.375, 5.934] | 1.958 [1.915, 1.973] |
| 64 keys, 64B, 3R/4W | Trace | 353.852 [291.407, 406.441] | 286.418 [240.059, 344.453] | 23.724 [22.920, 23.912] | 3.819 [3.726, 4.284] |
| 64 keys, 64B, 3R/4W | Edge | 357.077 [325.422, 378.269] | 261.004 [220.968, 296.663] | 26.340 [24.391, 27.710] | 3.882 [3.848, 3.939] |
| 64 keys, 64B, 3R/4W | Partition | 409.454 [409.209, 418.230] | 362.518 [347.073, 377.147] | 22.065 [19.965, 22.278] | 3.801 [3.788, 3.854] |
| 64 keys, 64B, 3R/4W | ArcSwap | 105.390 [101.119, 108.379] | 103.637 [98.771, 105.456] | 11.210 [10.702, 11.230] | 3.526 [3.526, 3.527] |
| 64 keys, 64B, 3R/4W | RwLock + Arc | 96.353 [92.587, 102.402] | 94.120 [89.848, 100.270] | 2.593 [2.535, 2.885] | 2.150 [2.111, 2.214] |
| 1024 keys, 64B, 3R/4W | Trace | 51.868 [50.918, 53.323] | 50.695 [49.846, 52.245] | 29.174 [28.157, 31.520] | 3.640 [3.633, 3.644] |
| 1024 keys, 64B, 3R/4W | Edge | 50.582 [48.740, 51.687] | 50.343 [47.270, 50.570] | 31.375 [26.794, 32.801] | 3.601 [3.590, 3.604] |
| 1024 keys, 64B, 3R/4W | Partition | 49.505 [43.035, 51.373] | 48.434 [41.967, 50.502] | 31.425 [31.129, 32.110] | 3.572 [3.565, 3.579] |
| 1024 keys, 64B, 3R/4W | ArcSwap | 16.952 [16.537, 18.095] | 16.651 [16.165, 17.509] | 10.492 [9.178, 11.083] | 3.545 [3.521, 3.582] |
| 1024 keys, 64B, 3R/4W | RwLock + Arc | 14.717 [14.550, 14.845] | 14.416 [14.272, 14.595] | 4.094 [4.076, 4.239] | 2.841 [2.819, 2.859] |

### What improves, and what reverses

- **8 keys, 4096B, 0R/1W:** Partition improves Trace's median completed rate
  by 15.39% and Edge's by 4.38%, but its 0.672M/s low run is preserved.
  ArcSwap has a broad 0.735–2.172M/s range, and RwLock + Arc is consistently
  faster at 2.730–2.867M/s. This workload does not establish a candidate win
  against the strongest baseline.
- **1024 keys, 0R/1W:** Partition's 73.105k/s completed median is lower than
  Trace 75.617k/s and Edge 77.370k/s, despite a shorter collector interval.
  All three candidates still exceed both Arc-control ranges in these runs.
- **1024 keys, 3R/1W:** Partition lowers median online collection wall from
  Trace 180.738ms to 80.139ms, yet completed writes decrease **13.20%**,
  from 74.069k/s to 64.296k/s. Whole-process CPU per completed write rises
  from 56.143 microseconds to 62.817 microseconds. That normalization includes
  different amounts of reader work, so it is not isolated writer CPU.
- **16,384 keys, 3R/1W:** Trace/Edge/Partition collection medians are
  384.395/4.350/3.403ms, but completed writes are only
  4.403/4.567/4.713k/s. Partition's collector wall is about **113 times
  smaller than Trace's**, while complete writer median improves **7.05%**
  and ranges overlap. Reader P99.9 worsens in the separate latency pass.
- **64 keys, 3R/4W:** Partition's completed range 347.073–377.147k/s lies
  above Trace's 240.059–344.453k/s and Edge's 220.968–296.663k/s in this
  campaign. Median gains are **26.57%** and **38.89%**. Its reader median is
  lower, 22.065M/s versus 23.724/26.340M/s, and its writer P99.9 is higher.
  The evidence is a throughput tradeoff, not a Pareto improvement.
- **1024 keys, 3R/4W:** Partition's 48.434k/s complete median is **4.46%**
  below Trace and **3.79%** below Edge, while all candidates remain above
  both Arc-control ranges. Median online collection wall falls from Trace
  164.271ms to Partition 52.273ms without creating an overall win.

These ratios compare medians within this C4 campaign. They do not combine
C3 and C4 runs as if they shared one controlled timing window. Three repeats
and visible virtual-machine variability do not establish population effect
sizes or causal attribution to one CPU mechanism.

### Complete lifecycle, online collector wall and final cleanup, milliseconds

The final drain is already included in the lifecycle interval; it must not
be added again. Online collector wall excludes final drain. A collector call
can cross the nominal 500ms endpoint, so its elapsed sum and completion tail
can extend past the writer's active deadline. Arc controls' tiny collector
values are harness no-op calls; native cleanup occurs on their normal
reference-count/drop paths and is still charged to complete work.

| Workload | Backend | Lifecycle ms | Online collect ms | Final drain ms | Domain drop ms | Process wall ms |
| --- | --- | --- | --- | --- | --- | --- |
| 8 keys, 4096B, 0R/1W | Trace | 504.079 [503.378, 504.667] | 150.994 [147.839, 159.140] | 0.001 [0.001, 0.007] | 0.002 [0.001, 0.002] | 511.000 [508.465, 513.501] |
| 8 keys, 4096B, 0R/1W | Edge | 502.806 [502.493, 503.571] | 150.953 [148.059, 151.187] | 0.006 [0.000, 0.007] | 0.001 [0.001, 0.002] | 506.857 [506.326, 508.256] |
| 8 keys, 4096B, 0R/1W | Partition | 504.595 [503.288, 511.951] | 129.788 [127.038, 134.745] | 0.004 [0.000, 0.014] | 0.010 [0.003, 0.124] | 513.304 [511.518, 517.804] |
| 8 keys, 4096B, 0R/1W | ArcSwap | 502.503 [502.464, 546.644] | 0.043 [0.041, 0.069] | 0.000 [0.000, 0.000] | 0.002 [0.002, 0.002] | 507.511 [506.457, 560.527] |
| 8 keys, 4096B, 0R/1W | RwLock + Arc | 502.795 [502.671, 503.337] | 0.049 [0.049, 0.055] | 0.000 [0.000, 0.000] | 0.002 [0.002, 0.003] | 511.796 [506.968, 513.306] |
| 1024 keys, 64B, 0R/1W | Trace | 503.170 [502.994, 505.721] | 30.487 [28.758, 34.232] | 0.033 [0.027, 0.041] | 0.186 [0.030, 0.188] | 511.203 [509.069, 519.722] |
| 1024 keys, 64B, 0R/1W | Edge | 503.397 [503.071, 503.763] | 11.797 [11.242, 12.367] | 0.006 [0.000, 0.010] | 0.063 [0.059, 0.154] | 510.327 [507.790, 510.836] |
| 1024 keys, 64B, 0R/1W | Partition | 503.163 [502.887, 504.040] | 8.990 [8.811, 9.503] | 0.009 [0.006, 0.009] | 0.237 [0.129, 0.242] | 510.182 [508.061, 511.513] |
| 1024 keys, 64B, 0R/1W | ArcSwap | 502.938 [502.847, 503.490] | 0.052 [0.050, 0.052] | 0.000 [0.000, 0.000] | 0.049 [0.049, 0.056] | 509.718 [507.438, 510.769] |
| 1024 keys, 64B, 0R/1W | RwLock + Arc | 503.153 [502.720, 504.221] | 0.058 [0.052, 0.122] | 0.000 [0.000, 0.000] | 0.050 [0.049, 0.053] | 508.384 [508.250, 511.379] |
| 1024 keys, 64B, 3R/1W | Trace | 507.411 [506.185, 518.648] | 180.738 [173.303, 188.799] | 0.036 [0.027, 0.041] | 0.063 [0.059, 0.069] | 522.882 [511.046, 548.726] |
| 1024 keys, 64B, 3R/1W | Edge | 506.585 [506.581, 507.124] | 121.818 [115.536, 122.642] | 0.001 [0.001, 0.008] | 0.065 [0.048, 0.164] | 512.907 [512.163, 513.177] |
| 1024 keys, 64B, 3R/1W | Partition | 507.191 [507.155, 507.244] | 80.139 [79.225, 81.688] | 0.001 [0.001, 0.001] | 0.132 [0.080, 0.194] | 516.023 [512.265, 518.453] |
| 1024 keys, 64B, 3R/1W | ArcSwap | 507.761 [506.465, 508.534] | 0.044 [0.044, 0.047] | 0.000 [0.000, 0.000] | 0.051 [0.050, 0.058] | 518.894 [514.718, 520.495] |
| 1024 keys, 64B, 3R/1W | RwLock + Arc | 506.461 [505.109, 506.605] | 0.044 [0.044, 0.048] | 0.000 [0.000, 0.000] | 0.072 [0.062, 0.123] | 515.039 [510.896, 515.998] |
| 16384 keys, 64B, 3R/1W | Trace | 508.494 [507.965, 508.760] | 384.395 [360.294, 386.100] | 0.557 [0.476, 0.712] | 0.955 [0.788, 1.334] | 605.006 [601.393, 635.551] |
| 16384 keys, 64B, 3R/1W | Edge | 509.220 [508.197, 511.532] | 4.350 [4.221, 4.459] | 0.003 [0.002, 0.003] | 2.014 [1.955, 2.711] | 609.509 [608.799, 614.266] |
| 16384 keys, 64B, 3R/1W | Partition | 508.468 [508.099, 509.218] | 3.403 [3.288, 3.585] | 0.002 [0.001, 0.002] | 2.311 [2.299, 2.453] | 604.795 [603.693, 650.986] |
| 16384 keys, 64B, 3R/1W | ArcSwap | 514.579 [510.241, 519.000] | 0.052 [0.046, 0.055] | 0.000 [0.000, 0.000] | 1.752 [1.581, 2.146] | 545.957 [541.696, 546.797] |
| 16384 keys, 64B, 3R/1W | RwLock + Arc | 510.932 [507.991, 513.686] | 0.052 [0.046, 0.052] | 0.000 [0.000, 0.000] | 1.488 [1.383, 1.556] | 538.117 [529.703, 538.281] |
| 64 keys, 64B, 3R/4W | Trace | 618.956 [590.525, 702.295] | 586.804 [552.574, 590.349] | 26.311 [22.101, 100.575] | 0.006 [0.005, 0.008] | 630.964 [601.526, 714.780] |
| 64 keys, 64B, 3R/4W | Edge | 687.621 [638.840, 736.830] | 557.821 [549.660, 640.531] | 68.696 [28.822, 168.318] | 0.216 [0.131, 0.233] | 702.581 [652.901, 753.314] |
| 64 keys, 64B, 3R/4W | Partition | 576.942 [543.237, 590.031] | 521.164 [497.280, 525.381] | 25.712 [7.826, 78.054] | 0.005 [0.005, 0.007] | 588.118 [550.977, 603.135] |
| 64 keys, 64B, 3R/4W | ArcSwap | 512.217 [508.700, 515.096] | 0.041 [0.041, 0.042] | 0.000 [0.000, 0.000] | 0.010 [0.009, 0.094] | 517.465 [512.480, 519.422] |
| 64 keys, 64B, 3R/4W | RwLock + Arc | 512.195 [510.781, 515.535] | 0.047 [0.046, 0.395] | 0.000 [0.000, 0.000] | 0.005 [0.005, 0.007] | 518.980 [517.228, 521.672] |
| 1024 keys, 64B, 3R/4W | Trace | 511.660 [511.125, 512.238] | 164.271 [147.259, 217.580] | 0.035 [0.027, 0.037] | 0.058 [0.046, 0.070] | 517.262 [516.294, 518.045] |
| 1024 keys, 64B, 3R/4W | Edge | 511.607 [503.114, 516.859] | 84.280 [83.747, 133.020] | 0.016 [0.001, 0.018] | 0.055 [0.053, 0.059] | 534.657 [521.164, 538.789] |
| 1024 keys, 64B, 3R/4W | Partition | 512.697 [509.126, 513.542] | 52.273 [45.321, 86.584] | 0.003 [0.001, 0.019] | 0.061 [0.060, 0.072] | 519.306 [514.264, 519.537] |
| 1024 keys, 64B, 3R/4W | ArcSwap | 512.722 [510.235, 526.365] | 0.051 [0.042, 0.063] | 0.000 [0.000, 0.000] | 0.241 [0.072, 0.291] | 524.651 [514.816, 542.308] |
| 1024 keys, 64B, 3R/4W | RwLock + Arc | 512.325 [509.781, 512.764] | 0.047 [0.044, 0.050] | 0.000 [0.000, 0.000] | 0.118 [0.113, 0.200] | 517.589 [516.582, 521.966] |

At 64 keys/3R4W, Trace/Edge/Partition median writer windows report
353.852/357.077/409.454k/s. Completed medians are only
286.418/261.004/362.518k/s. In particular, ranking Trace against Edge changes
when the tail is charged. Final-drain medians are 26.311/68.696/25.712ms;
Edge's largest final drain is 168.318ms and Partition's is 78.054ms.
The online collector interval is also long, so final drain alone does not
explain the complete ranking. Background work crossing worker completion,
thread joins, final validation and Domain destruction all remain in lifecycle.

The next table normalizes online collector wall and whole-process CPU by
successful writes, using per-run ratios before taking medians. It avoids
crediting a collector solely for processing fewer successful writes, but
still reflects varying reader pressure and schedule. Collector wall is not
CPU and these two columns must not be added together.

| Workload | Backend | Online collection us / completed write | Whole-process CPU us / completed write | Max pending-root observation |
| --- | --- | --- | --- | --- |
| 8 keys, 4096B, 0R/1W | Trace | 0.193 [0.175, 0.219] | 0.666 [0.633, 0.744] | 64 [64, 64] |
| 8 keys, 4096B, 0R/1W | Edge | 0.175 [0.167, 0.194] | 0.618 [0.604, 0.683] | 64 [64, 64] |
| 8 keys, 4096B, 0R/1W | Partition | 0.149 [0.138, 0.378] | 0.574 [0.564, 1.593] | 64 [64, 64] |
| 1024 keys, 64B, 0R/1W | Trace | 0.770 [0.756, 0.983] | 13.579 [13.546, 14.897] | 64 [64, 64] |
| 1024 keys, 64B, 0R/1W | Edge | 0.315 [0.288, 0.321] | 13.842 [13.623, 14.203] | 64 [64, 64] |
| 1024 keys, 64B, 0R/1W | Partition | 0.258 [0.237, 0.258] | 14.113 [13.929, 14.605] | 64 [64, 64] |
| 1024 keys, 64B, 3R/1W | Trace | 4.915 [4.340, 5.036] | 56.143 [53.299, 60.374] | 105 [78, 119] |
| 1024 keys, 64B, 3R/1W | Edge | 3.284 [3.278, 3.590] | 59.079 [55.168, 61.119] | 220 [99, 231] |
| 1024 keys, 64B, 3R/1W | Partition | 2.430 [2.097, 2.614] | 62.817 [54.176, 65.693] | 117 [97, 119] |
| 16384 keys, 64B, 3R/1W | Trace | 172.366 [163.433, 174.561] | 1104.649 [1060.399, 1208.412] | 12 [12, 38] |
| 16384 keys, 64B, 3R/1W | Edge | 1.807 [1.800, 1.922] | 914.503 [884.689, 924.071] | 5 [4, 5] |
| 16384 keys, 64B, 3R/1W | Partition | 1.399 [1.370, 1.601] | 908.745 [876.896, 940.971] | 4 [4, 5] |
| 64 keys, 64B, 3R/4W | Trace | 3.310 [2.717, 3.502] | 21.019 [18.775, 25.410] | 98796 [71401, 107853] |
| 64 keys, 64B, 3R/4W | Edge | 3.376 [2.943, 3.569] | 21.949 [20.306, 23.844] | 79535 [65774, 94112] |
| 64 keys, 64B, 3R/4W | Partition | 2.512 [2.428, 2.544] | 18.489 [18.171, 18.819] | 53860 [41902, 67336] |
| 1024 keys, 64B, 3R/4W | Trace | 6.441 [5.514, 8.379] | 140.177 [136.476, 142.434] | 281 [128, 343] |
| 1024 keys, 64B, 3R/4W | Edge | 3.306 [3.258, 5.445] | 142.274 [138.771, 147.371] | 122 [80, 268] |
| 1024 keys, 64B, 3R/4W | Partition | 2.105 [1.763, 4.017] | 144.110 [138.657, 165.746] | 115 [48, 139] |

For the 64-key conflict condition, observed pending-root maxima reach
107,853 Trace, 94,112 Edge and 67,336 Partition across repeats. These are
collection-observation counts derived from retained roots plus newly cut
roots, not continuous uncut-chain peaks or resident bytes. The concurrent
harness does not emit indexed_births, examined_deaths or historical_queries;
fixed sequential counter totals must not be presented as measured concurrent
work. It also does not provide a continuous current-native live-object trace.
The fixed per-identity experiment supplies the directly comparable native
support evidence; differently scoped concurrent retained-entry fields do not.

## 4. Separate latency pass: actual load, tails, conflicts and sample limits

Latency-pass writer samples include every completed logical write, its
failed retries, native cleanup and the inline collection at every 64th
successful write. Point readers sample one operation per 64. The throughput
pass samples neither role. No pacing is used in C4: all offered-rate and
skipped-period fields are zero. Consequently actual saturated writer rates
differ by backend, and reader-tail ratios are not fixed-load causal effects.
The emitted quantiles are checked for monotonicity and all summary arithmetic
is recomputed; individual raw latency samples were not saved, so the audit
cannot independently reconstruct each emitted per-run quantile.

### Writer latency and the actual measured write pressure

| Workload | Backend | Latency-pass writer-window k/s | Writer P99 us | Writer P99.9 us | Writer samples |
| --- | --- | --- | --- | --- | --- |
| 8 keys, 4096B, 0R/1W | Trace | 1419.223 [1357.369, 1424.598] | 7.553 [7.529, 7.610] | 47.774 [43.148, 49.022] | 709632 [678704, 712304] |
| 8 keys, 4096B, 0R/1W | Edge | 1493.356 [1423.329, 1510.063] | 8.791 [8.357, 8.914] | 43.666 [43.021, 43.739] | 746704 [711680, 755072] |
| 8 keys, 4096B, 0R/1W | Partition | 1727.575 [821.258, 1776.626] | 7.368 [7.327, 7.681] | 32.189 [31.242, 263.294] | 863792 [410768, 888384] |
| 8 keys, 4096B, 0R/1W | ArcSwap | 1939.288 [1778.278, 1973.951] | 0.580 [0.569, 0.591] | 25.503 [25.372, 36.748] | 969648 [889232, 986976] |
| 8 keys, 4096B, 0R/1W | RwLock + Arc | 2458.697 [2062.093, 2530.254] | 0.448 [0.441, 0.486] | 19.409 [18.154, 20.359] | 1229360 [1031056, 1265136] |
| 1024 keys, 64B, 0R/1W | Trace | 76.413 [64.799, 78.705] | 86.665 [78.943, 105.163] | 270.724 [218.465, 404.507] | 38208 [32416, 39392] |
| 1024 keys, 64B, 0R/1W | Edge | 77.033 [76.446, 77.452] | 77.614 [76.426, 77.990] | 216.180 [208.945, 243.076] | 38528 [38224, 38736] |
| 1024 keys, 64B, 0R/1W | Partition | 75.696 [72.019, 78.845] | 77.524 [75.770, 85.089] | 234.049 [201.639, 302.089] | 37856 [36016, 39440] |
| 1024 keys, 64B, 0R/1W | ArcSwap | 38.612 [37.589, 39.114] | 114.161 [107.613, 118.305] | 295.686 [292.351, 299.354] | 19312 [18800, 19568] |
| 1024 keys, 64B, 0R/1W | RwLock + Arc | 38.233 [38.163, 38.935] | 116.270 [116.109, 119.061] | 286.895 [270.000, 303.688] | 19120 [19088, 19472] |
| 1024 keys, 64B, 3R/1W | Trace | 75.570 [68.515, 80.207] | 50.076 [38.938, 53.039] | 177.494 [148.524, 431.753] | 37792 [34272, 40112] |
| 1024 keys, 64B, 3R/1W | Edge | 70.000 [64.011, 70.190] | 51.972 [51.769, 94.967] | 313.978 [256.368, 407.095] | 35008 [32016, 35104] |
| 1024 keys, 64B, 3R/1W | Partition | 65.722 [65.102, 68.216] | 57.707 [47.826, 68.996] | 490.834 [307.152, 518.434] | 32864 [32560, 34112] |
| 1024 keys, 64B, 3R/1W | ArcSwap | 36.586 [18.980, 38.267] | 83.687 [76.704, 119.425] | 593.728 [380.825, 7238.910] | 18304 [9680, 19136] |
| 1024 keys, 64B, 3R/1W | RwLock + Arc | 29.818 [14.265, 31.552] | 163.460 [140.550, 2052.002] | 720.132 [494.945, 4705.641] | 14912 [7136, 15776] |
| 16384 keys, 64B, 3R/1W | Trace | 4.361 [3.278, 4.495] | 1018.048 [664.835, 1205.378] | 2899.802 [1151.832, 4584.862] | 2192 [1648, 2256] |
| 16384 keys, 64B, 3R/1W | Edge | 4.859 [4.704, 4.863] | 441.448 [412.620, 502.896] | 1330.394 [755.153, 2188.360] | 2432 [2352, 2432] |
| 16384 keys, 64B, 3R/1W | Partition | 4.641 [4.525, 4.772] | 455.063 [420.785, 509.512] | 672.784 [653.500, 1271.415] | 2336 [2272, 2400] |
| 16384 keys, 64B, 3R/1W | ArcSwap | 2.205 [2.168, 2.560] | 2090.364 [744.527, 2433.572] | 5130.241 [1230.872, 8296.540] | 1120 [1104, 1296] |
| 16384 keys, 64B, 3R/1W | RwLock + Arc | 2.320 [1.144, 2.364] | 911.385 [787.394, 6852.065] | 2390.443 [2210.109, 11667.844] | 1168 [576, 1184] |
| 64 keys, 64B, 3R/4W | Trace | 356.953 [354.328, 410.211] | 66.999 [66.069, 85.245] | 246.993 [199.540, 410.797] | 178592 [177312, 205152] |
| 64 keys, 64B, 3R/4W | Edge | 382.555 [304.868, 390.739] | 64.484 [63.729, 67.331] | 252.366 [205.936, 1970.529] | 191328 [159024, 195760] |
| 64 keys, 64B, 3R/4W | Partition | 403.596 [382.458, 413.408] | 80.516 [70.892, 81.471] | 307.672 [217.416, 334.889] | 202592 [191280, 206720] |
| 64 keys, 64B, 3R/4W | ArcSwap | 116.322 [104.263, 120.505] | 393.131 [378.013, 414.957] | 865.895 [797.485, 984.246] | 58176 [52160, 60304] |
| 64 keys, 64B, 3R/4W | RwLock + Arc | 94.666 [92.579, 95.051] | 407.647 [387.237, 431.470] | 1130.737 [830.772, 1133.662] | 47376 [46304, 47568] |
| 1024 keys, 64B, 3R/4W | Trace | 53.376 [32.859, 55.505] | 1223.927 [1179.481, 1454.935] | 3831.793 [3792.412, 6496.304] | 26736 [16464, 27776] |
| 1024 keys, 64B, 3R/4W | Edge | 48.030 [47.703, 50.661] | 1310.041 [1252.403, 1347.412] | 5064.143 [4570.530, 6249.045] | 24048 [23888, 25360] |
| 1024 keys, 64B, 3R/4W | Partition | 46.766 [33.672, 51.326] | 1328.433 [1219.113, 1934.080] | 5386.822 [4769.917, 11129.268] | 23424 [17232, 25712] |
| 1024 keys, 64B, 3R/4W | ArcSwap | 17.005 [16.307, 17.126] | 3602.980 [3403.738, 3746.540] | 11210.001 [8343.483, 12711.752] | 8528 [8192, 8592] |
| 1024 keys, 64B, 3R/4W | RwLock + Arc | 14.126 [13.807, 15.244] | 2259.407 [2236.684, 2402.500] | 5802.826 [5239.156, 5913.902] | 7104 [6944, 7648] |

### Reader latency, using the same separately measured writer pressure

| Workload | Backend | Reader P99 ns | Reader P99.9 ns | Reader samples |
| --- | --- | --- | --- | --- |
| 1024 keys, 64B, 3R/1W | Trace | 739.000 [718.000, 747.000] | 1023.000 [1020.000, 1134.000] | 218127 [125065, 230350] |
| 1024 keys, 64B, 3R/1W | Edge | 695.000 [693.000, 696.000] | 1028.000 [1017.000, 1031.000] | 233848 [215166, 237729] |
| 1024 keys, 64B, 3R/1W | Partition | 706.000 [679.000, 726.000] | 1017.000 [988.000, 1038.000] | 229924 [194470, 231759] |
| 1024 keys, 64B, 3R/1W | ArcSwap | 836.000 [623.000, 860.000] | 1877.000 [1422.000, 2885.000] | 93510 [84057, 127190] |
| 1024 keys, 64B, 3R/1W | RwLock + Arc | 1176.000 [1065.000, 1430.000] | 23642.000 [20501.000, 31288.000] | 42301 [39295, 46484] |
| 16384 keys, 64B, 3R/1W | Trace | 937.000 [917.000, 942.000] | 1912.000 [1889.000, 2762.000] | 61221 [56933, 63202] |
| 16384 keys, 64B, 3R/1W | Edge | 840.000 [832.000, 849.000] | 7030.000 [2919.000, 15990.000] | 65612 [65512, 65759] |
| 16384 keys, 64B, 3R/1W | Partition | 851.000 [844.000, 865.000] | 9504.000 [3705.000, 11931.000] | 64312 [62102, 66269] |
| 16384 keys, 64B, 3R/1W | ArcSwap | 765.000 [763.000, 789.000] | 8906.000 [1926.000, 14408.000] | 64378 [58118, 66410] |
| 16384 keys, 64B, 3R/1W | RwLock + Arc | 1003.000 [991.000, 1013.000] | 26194.000 [22665.000, 35526.000] | 42835 [18547, 43882] |
| 64 keys, 64B, 3R/4W | Trace | 1353.000 [1149.000, 1391.000] | 2123.000 [2030.000, 2417.000] | 197133 [180167, 210752] |
| 64 keys, 64B, 3R/4W | Edge | 1463.000 [1348.000, 1562.000] | 2146.000 [2043.000, 2314.000] | 153935 [109935, 177723] |
| 64 keys, 64B, 3R/4W | Partition | 1405.000 [1385.000, 1460.000] | 2350.000 [2316.000, 3364.000] | 167361 [162063, 171543] |
| 64 keys, 64B, 3R/4W | ArcSwap | 981.000 [915.000, 1118.000] | 4035.000 [2327.000, 6576.000] | 82491 [80839, 85018] |
| 64 keys, 64B, 3R/4W | RwLock + Arc | 21665.000 [19520.000, 21830.000] | 95580.000 [88388.000, 103749.000] | 20045 [19193, 21274] |
| 1024 keys, 64B, 3R/4W | Trace | 734.000 [710.000, 755.000] | 1883.000 [1614.000, 2137.000] | 231213 [128328, 242622] |
| 1024 keys, 64B, 3R/4W | Edge | 700.000 [685.000, 722.000] | 1829.000 [1791.000, 1898.000] | 230730 [220189, 242831] |
| 1024 keys, 64B, 3R/4W | Partition | 724.000 [663.000, 874.000] | 1954.000 [1552.000, 2301.000] | 216503 [208583, 250732] |
| 1024 keys, 64B, 3R/4W | ArcSwap | 866.000 [863.000, 890.000] | 3100.000 [2576.000, 6489.000] | 85882 [85289, 85942] |
| 1024 keys, 64B, 3R/4W | RwLock + Arc | 2141.000 [2111.000, 2855.000] | 53705.000 [46257.000, 60286.000] | 34890 [30271, 38649] |

At 16,384 keys/3R1W, Partition reader P99.9 is
**9504ns [3705, 11931]**, versus Trace **1912ns [1889, 2762]** and Edge
**7030ns [2919, 15990]**. Partition's writer P99.9 improves to 672.784us
versus Trace 2899.802us and Edge 1330.394us. These opposite directions
remain visible; the different saturated rates and only three runs preclude
a single fixed-load latency claim.

At 64 keys/3R4W, Partition writer P99.9 is **307.672us [217.416, 334.889]**,
versus Trace **246.993us [199.540, 410.797]** and Edge
**252.366us [205.936, 1970.529]**. Reader P99.9 medians are
2350/2123/2146ns for Partition/Trace/Edge. The completed-throughput improvement
therefore comes with visible latency and reader-throughput tradeoffs in this
measurement, not an unqualified improvement.

The minimum nonempty writer sample count is **576**, in the low
16,384-key RwLock run; minimum reader sample count is **18,547**. A writer
P99.9 based on hundreds or a few thousand samples is governed by roughly the
last one to a few observations. It cannot certify a stable population tail.
The complete sample ranges, including slow outliers, are retained above.

### Failed conditional proposals per completed write

Each value below is a per-run failed/successful ratio, summarized afterward.
Single-writer runs have exactly zero failures. Failed proposals are not
silently retried without paying their value construction and destruction.

| Workload | Backend | Throughput pass failed/successful | Latency pass failed/successful |
| --- | --- | --- | --- |
| 64 keys, 64B, 3R/4W | Trace | 1.499 [1.340, 1.855] | 1.533 [1.438, 1.827] |
| 64 keys, 64B, 3R/4W | Edge | 1.574 [1.241, 1.777] | 1.765 [1.064, 1.898] |
| 64 keys, 64B, 3R/4W | Partition | 1.805 [1.798, 1.813] | 1.820 [1.713, 1.976] |
| 64 keys, 64B, 3R/4W | ArcSwap | 1.119 [1.116, 1.154] | 1.056 [1.020, 1.157] |
| 64 keys, 64B, 3R/4W | RwLock + Arc | 0.711 [0.630, 0.719] | 0.711 [0.701, 0.732] |
| 1024 keys, 64B, 3R/4W | Trace | 2.389 [2.284, 2.451] | 2.375 [2.177, 2.455] |
| 1024 keys, 64B, 3R/4W | Edge | 2.327 [2.278, 2.439] | 2.299 [2.268, 2.468] |
| 1024 keys, 64B, 3R/4W | Partition | 2.370 [1.917, 2.479] | 2.180 [1.316, 2.442] |
| 1024 keys, 64B, 3R/4W | ArcSwap | 1.154 [0.782, 1.246] | 1.196 [1.133, 1.210] |
| 1024 keys, 64B, 3R/4W | RwLock + Arc | 1.282 [1.227, 1.315] | 1.320 [1.300, 1.331] |

The mechanisms remain optimistic conditional publication on one shared root.
Their complete rates already pay for failed allocations, directory staging
and CAS/lock failures. These measurements do not show that conflicting
writers ceased to serialize publication or that failed-proposal costs have
been mathematically eliminated.

## 5. Limits of the hardware and the conclusion

The exposed CPU is Intel Xeon Platinum 8573C under a guest/hypervisor. Recorded
affinity succeeds on logical CPUs 0 through 8, but physical-core exclusivity,
NUMA placement, CPU quota and host interference are not verified. The PMU
self-cycle probe fails with ENOENT (2). No cycle, cache-miss, coherence-traffic,
energy or physical-memory claim is made from elapsed times alone. RandomState
seeds differ between processes; allocation addresses and OS scheduling also
remain uncontrolled. There are only three repetitions.

The native path is no longer a restricted scalar observation: it includes
non-Clone allocation, real permission acquisition/projection, native byte
reads, immutable directory staging, conditional publication, conflicts,
reclamation, final cleanup and native destruction. That makes the positive
and negative paths meaningful for this implementation. It does not test
unbounded participant registration, multi-location nonconflicting writers,
Q's production dynamic-layout representation, crash recovery, synchronous
durable I/O, arbitrary transaction isolation or every Rust execution.
The mathematical and unsafe-code reviews separately delimit those claims.

The narrow conclusion is that persistent per-object owner inventory is not
mandatory in this ownership partition construction, and its removal can
improve complete native concurrent throughput in a measured region. Remaining
directory-copy, old-Root membership, private-proposal and publication costs
are still material. The collision/Root counterexample and the three concurrent
median regressions are part of the result. None is discarded as an exception.

## Appendix A. Fixed-count setup, final drain and Domain drop

Each entry is median [minimum, maximum], milliseconds. These are components
already included in the corresponding lifecycle table, not additional costs
to add to its totals.

| Condition | Backend | Setup ms | Final drain ms | Domain drop ms | Whole-process CPU ms |
| --- | --- | --- | --- | --- | --- |
| 64 sparse / Entry | Trace | 0.100 [0.096, 0.102] | 0.006 [0.006, 0.006] | 0.003 [0.003, 0.003] | 4.709 [4.613, 5.577] |
| 64 sparse / Entry | Edge | 0.105 [0.098, 0.121] | 0.000 [0.000, 0.000] | 0.007 [0.007, 0.008] | 5.568 [5.042, 7.766] |
| 64 sparse / Entry | Partition | 0.102 [0.101, 0.176] | 0.000 [0.000, 0.000] | 0.006 [0.006, 0.007] | 5.593 [5.421, 5.990] |
| 64 sparse / Root | Trace | 0.175 [0.120, 0.186] | 0.012 [0.012, 0.012] | 0.004 [0.004, 0.004] | 6.964 [5.986, 9.006] |
| 64 sparse / Root | Edge | 0.106 [0.104, 0.123] | 0.010 [0.010, 0.010] | 0.004 [0.004, 0.005] | 6.023 [5.414, 6.191] |
| 64 sparse / Root | Partition | 0.127 [0.096, 0.234] | 0.007 [0.006, 0.007] | 0.004 [0.003, 0.004] | 5.727 [5.530, 6.156] |
| 1024 sparse / Entry | Trace | 1.430 [1.327, 1.502] | 0.028 [0.027, 0.028] | 0.094 [0.053, 0.107] | 33.202 [26.397, 36.456] |
| 1024 sparse / Entry | Edge | 1.423 [1.337, 1.831] | 0.000 [0.000, 0.000] | 0.129 [0.067, 0.152] | 30.232 [27.905, 30.361] |
| 1024 sparse / Entry | Partition | 1.424 [1.261, 1.473] | 0.000 [0.000, 0.000] | 0.069 [0.062, 0.082] | 27.761 [27.707, 29.767] |
| 1024 sparse / Root | Trace | 1.717 [1.548, 2.282] | 0.144 [0.136, 0.185] | 0.363 [0.265, 0.456] | 33.098 [31.433, 33.145] |
| 1024 sparse / Root | Edge | 1.949 [1.572, 1.965] | 0.126 [0.118, 0.182] | 0.254 [0.248, 0.290] | 32.953 [32.859, 39.815] |
| 1024 sparse / Root | Partition | 1.510 [1.480, 1.558] | 0.071 [0.069, 0.096] | 0.229 [0.182, 0.248] | 33.220 [31.660, 41.298] |
| 16384 sparse / Entry | Trace | 110.151 [102.007, 162.691] | 0.406 [0.403, 0.409] | 1.662 [1.582, 1.904] | 658.056 [622.788, 758.383] |
| 16384 sparse / Entry | Edge | 109.566 [106.197, 111.087] | 0.001 [0.001, 0.003] | 5.132 [3.591, 5.843] | 683.581 [598.127, 756.960] |
| 16384 sparse / Entry | Partition | 114.938 [112.596, 142.155] | 0.001 [0.001, 0.001] | 3.212 [2.948, 3.653] | 636.537 [629.534, 661.172] |
| 16384 sparse / Root | Trace | 114.519 [110.552, 118.474] | 1.216 [1.120, 1.245] | 2.636 [2.370, 2.933] | 630.132 [619.243, 670.191] |
| 16384 sparse / Root | Edge | 122.585 [111.727, 128.904] | 1.706 [1.526, 3.380] | 3.452 [3.242, 3.909] | 640.721 [623.434, 696.494] |
| 16384 sparse / Root | Partition | 122.777 [118.695, 132.435] | 0.852 [0.807, 1.274] | 4.716 [4.078, 4.833] | 655.912 [650.284, 685.437] |
| 1024 collision / Entry | Trace | 1.776 [1.538, 1.895] | 0.027 [0.027, 0.031] | 0.054 [0.053, 0.064] | 15.515 [14.305, 16.867] |
| 1024 collision / Entry | Edge | 1.699 [1.407, 1.981] | 0.000 [0.000, 0.000] | 0.075 [0.067, 0.139] | 17.083 [16.237, 19.458] |
| 1024 collision / Entry | Partition | 1.412 [1.346, 1.772] | 0.000 [0.000, 0.000] | 0.055 [0.052, 0.059] | 16.021 [13.670, 18.054] |
| 1024 collision / Root | Trace | 1.751 [1.518, 2.416] | 0.132 [0.131, 0.184] | 0.245 [0.230, 3.495] | 22.620 [20.472, 47.430] |
| 1024 collision / Root | Edge | 1.825 [1.519, 2.071] | 0.135 [0.128, 0.371] | 0.267 [0.254, 0.276] | 32.648 [29.404, 35.484] |
| 1024 collision / Root | Partition | 1.743 [1.262, 2.547] | 0.073 [0.070, 0.077] | 0.212 [0.185, 0.260] | 35.393 [29.462, 44.877] |
| 16384 collision / Entry | Trace | 119.171 [114.014, 123.878] | 0.474 [0.447, 0.610] | 2.366 [2.209, 20.636] | 313.012 [296.378, 316.558] |
| 16384 collision / Entry | Edge | 130.377 [110.740, 288.358] | 0.001 [0.001, 0.001] | 3.873 [3.795, 4.327] | 313.669 [300.074, 511.742] |
| 16384 collision / Entry | Partition | 120.119 [118.003, 122.327] | 0.001 [0.000, 0.001] | 1.884 [1.653, 2.365] | 307.865 [305.249, 358.396] |
| 16384 collision / Root | Trace | 127.779 [118.540, 149.178] | 1.185 [1.038, 1.236] | 2.405 [2.392, 2.516] | 372.043 [346.837, 385.720] |
| 16384 collision / Root | Edge | 120.239 [116.575, 131.920] | 1.413 [1.358, 1.558] | 3.682 [3.567, 3.877] | 555.034 [541.440, 728.762] |
| 16384 collision / Root | Partition | 132.575 [117.419, 135.400] | 0.951 [0.943, 1.157] | 3.397 [3.059, 4.012] | 564.634 [541.959, 621.483] |
| 64 full / Entry | Trace | 0.104 [0.101, 0.313] | 0.003 [0.003, 0.004] | 0.005 [0.005, 0.006] | 9.548 [8.602, 10.687] |
| 64 full / Entry | Edge | 0.105 [0.104, 0.202] | 0.001 [0.001, 0.001] | 0.024 [0.024, 0.024] | 10.212 [9.437, 10.502] |
| 64 full / Entry | Partition | 0.137 [0.095, 0.149] | 0.001 [0.001, 0.001] | 0.004 [0.004, 0.004] | 8.909 [8.286, 13.156] |
| 64 full / Root | Trace | 0.124 [0.117, 0.124] | 0.011 [0.010, 0.011] | 0.006 [0.005, 0.006] | 10.765 [8.587, 14.022] |
| 64 full / Root | Edge | 0.235 [0.149, 0.264] | 0.012 [0.011, 0.012] | 0.024 [0.024, 0.162] | 12.032 [10.874, 12.141] |
| 64 full / Root | Partition | 0.117 [0.107, 0.228] | 0.009 [0.009, 0.009] | 0.004 [0.004, 0.004] | 12.321 [10.704, 13.501] |

## Appendix B. Fixed-count completed commit rates

Rates below use the initialization-inclusive lifecycle. Sparse conditions
complete 2048 commits, while full conditions complete 64 all-key commits
(4096 native mutations). Their commit rates are comparable only among
variants within the same condition; a full commit does different work from
a sparse commit. Per-mutation rates and every raw rate remain in the CSV.

| Condition | Trace completed k commits/s | Edge completed k commits/s | Partition completed k commits/s |
| --- | --- | --- | --- |
| 64 sparse / Entry | 926.726 [774.336, 947.303] | 797.927 [654.845, 866.819] | 852.159 [764.276, 852.507] |
| 64 sparse / Root | 646.986 [640.908, 751.661] | 677.575 [594.682, 734.549] | 806.029 [579.713, 823.832] |
| 1024 sparse / Entry | 68.893 [65.457, 87.122] | 77.934 [76.387, 81.879] | 83.000 [77.461, 83.304] |
| 1024 sparse / Root | 71.342 [69.813, 74.374] | 69.791 [68.919, 72.713] | 72.617 [69.034, 73.098] |
| 16384 sparse / Entry | 3.146 [2.735, 3.326] | 3.073 [2.752, 3.468] | 3.170 [3.079, 3.200] |
| 16384 sparse / Root | 3.301 [3.092, 3.340] | 3.172 [2.873, 3.262] | 3.171 [3.032, 3.171] |
| 1024 collision / Entry | 191.236 [162.198, 204.394] | 148.992 [135.309, 159.108] | 166.254 [158.899, 196.982] |
| 1024 collision / Root | 110.286 [46.569, 140.990] | 70.535 [64.871, 80.354] | 67.105 [48.890, 78.850] |
| 16384 collision / Entry | 6.752 [6.625, 6.818] | 6.730 [4.071, 7.002] | 6.788 [5.484, 6.896] |
| 16384 collision / Root | 5.625 [5.450, 6.052] | 3.750 [2.841, 3.833] | 3.690 [3.233, 3.694] |
| 64 full / Entry | 11.570 [10.304, 12.658] | 9.668 [8.840, 10.172] | 11.255 [8.043, 11.665] |
| 64 full / Root | 10.335 [7.590, 11.774] | 8.496 [7.935, 8.665] | 9.240 [7.752, 10.383] |

