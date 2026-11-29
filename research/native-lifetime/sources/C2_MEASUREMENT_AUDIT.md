# C2 complete native-path measurement audit

## Verdict and fixed evidence

The follow-up identifies two avoidable costs in this particular construction:
SC stores after root acquisition, and the severe native allocation/reclamation
path under background collection. Changing certificate return/narrowing order
improves complete point reads. Moving collection into the sole writer every
64 successful writes changes the 4KiB pure-write result by more than an order
of magnitude **after final drain and Domain destruction are charged**.

The negative results remain substantial. At eight keys inline64 still loses
to both Arc controls, with much worse write P99/P99.9. Whole-snapshot traversal
barely improves. Release does not uniformly improve mixed reader tails. A
fixed offered write target does not produce identical actual load. None of
these results proves a universal native-engine advantage or eliminates the
physical support required by an outstanding borrow.

Frozen source commit: `3735ee5edc9f3f38eb509809f3f60a2baf134159`.
The complete declared campaign took **150.107352 seconds**, comprising
**144 processes, 432 raw role rows and 144 summary rows**. It used three
repetitions and separate one-second throughput/latency processes. The sum of
whole-process wall intervals is 149.242386 seconds; the outer total also
includes receipt/CSV processing between runs.

Binary SHA-256 identities:

- Default SC: `18afc829b8d0b4bf1cb4fdbd2c4d6e8187be6ecd3b3bf252816504cfd36c47fa`.
- Release feature: `4eae7a76bacbb4045f732ab195abdb55897b7e8b3d9342b7c1a4607b0ea29050`.

The separate `scripts/audit_followup.py` does not import the runner or rerun
experiments. It recomputes **10,344 nonempty summary numbers**, checks
**1,320 empty summary fields**, verifies all repeated groups and raw/summary
hashes, and reconstructs the exact original JSON stdout of every process:
**all 144 stdout hashes match**. All 17 bound source files match the frozen
Git commit; both available binaries match the recorded digests. All processes,
affinity flags and final semantic checks pass. This is independent
recomputation by the benchmark author, not a second-author implementation
audit. Core ownership and ordering reviews were performed separately.

All **96 candidate processes** reclaim exactly one old view and one native
object per successful measured write; final pending views are zero. Final
retained owners are exactly `N-1` unchanged objects still reachable from the
current map, not garbage. All **18 inline64 processes** have exactly
`floor(successful_writes / 64)` online collections. All **24 paced processes**
retain actual rates and skipped-period counts. Every C2 workload has at most
one writer and every recorded failed proposal count is zero; C2 makes no new
multi-writer scalability claim. See `results/followup/audit.json` for all
checks and per-run-derived aggregates.

## Reading the numbers

Every displayed range is the full three-run **min/max**, not a confidence
interval. Rates are from the unsampled throughput process unless explicitly
marked as latency-pass rates. Aggregate multi-reader throughput is not
single-call latency. Read-only ns/call is the inverse single-reader rate,
including the loop and amortized clock checks. Quantiles come from separate
instrumented processes: point reads are sampled 1/64, snapshots 1/1 and
**every write** is sampled. Clock overhead is present. The smallest nonempty
reader sample count is 72,612; the smallest writer count is 64,560.

The complete lifecycle interval starts immediately before the coordinator
waits at the start barrier. It conservatively includes remaining setup/barrier
wait and ends after final collection, final logical-state verification and
Domain destruction. Whole-process wall/CPU additionally includes initial
construction, reporting and quantile sorting. Collector times measure elapsed
time inside calls, not collector CPU. In mixed workloads process CPU includes
all readers, writer, auxiliary collector and instrumentation.

Point reads give up old-layout query rights before consuming the selected
native object; snapshots keep arbitrary query rights to their old layout.
Baselines use matching sorted cached-hash directories and conditional updates.
All writers target key zero; complete writes allocate/touch payload, rebuild
metadata, publish and pay ownership cleanup. Different process hash seeds and
allocator placements remain. C2 is a shared-guest, scoped immutable-map
experiment with O(N) directory rebuilding, not a mature mutable-map benchmark.

## 1. Certificate ordering: real point reads improve; scans change little

The inspected actual x86 hot path changes successful point reads from three
memory `xchg` instructions to one, and successful snapshots from two to one.
Native reads and root validation remain. The SC root announcement is still
present; this is not an RMW-free-read result. See
`results/c2-assembly-audit.json` for selected machine instructions.

| 64B payload, 1R/0W | SC ns/call | Release ns/call | SC reader P99.9, ns | Release reader P99.9, ns |
| --- | --- | --- | --- | --- |
| Point, 8 keys | 36.365 [35.780, 41.120] | 28.710 [27.451, 38.599] | 199 [197, 366] | 152 [146, 207] |
| Point, 64 keys | 39.672 [39.134, 40.719] | 34.664 [34.205, 34.980] | 238 [211, 272] | 203 [159, 207] |
| Snapshot, 64 keys | 143.143 [140.127, 238.557] | 140.699 [135.081, 141.456] | 1832 [1676, 1904] | 1826 [1578, 1937] |

The inverse-rate median decreases by **21.05%** for eight-key point reads and
**12.63%** for 64-key point reads. These are full native lookup paths, not
isolated atomic instruction times. Snapshot median decreases only **1.71%**;
traversal and native loads dominate that path. The SC snapshot range has a
large slow run, while the central rates are close. The Release eight-key point
range also overlaps the SC range. This limited campaign contains no Arc or
RwLock read-only rerun, so C1 timing numbers must not be combined with C2 as
though measured simultaneously.

### Saturated 64-key, 64B, 3R/1W

| Variant | Reader M/s | Writer k/s | Completed writer k/s | Latency-pass writer k/s | Reader P99.9, ns |
| --- | --- | --- | --- | --- | --- |
| Cut SC | 36.818 [35.292, 37.266] | 315.294 [293.407, 318.845] | 294.159 [288.038, 309.187] | 292.001 [248.364, 310.648] | 909 [791, 984] |
| Cut Release | 44.213 [20.796, 44.513] | 323.959 [280.070, 338.708] | 307.773 [268.343, 311.217] | 303.138 [266.573, 306.792] | 918 [880, 992] |

The Release reader-throughput median is higher, but its **20.796M/s** low run
is below all three SC runs. Reader P99.9 is **918ns** versus **909ns** for SC:
there is no tail dominance. Both write pressure and guest scheduling vary.
SC complete-lifecycle median is 1019.759ms [1018.642, 1084.476]; Release is
1052.620ms [1043.976, 1088.374]. Final-drain medians are 8.779ms and 28.897ms,
respectively, with Release reaching 54.095ms. Total process CPU medians are
4.324s and 4.359s. Removing two read-side SC stores leaves substantial
allocation and retirement cost on this saturated path.

## 2. Offered 100k writes/s: preserve actual load and write-tail reversals

These are 64-key, 64B, 3R/1W point workloads. The pacer schedules from the
actual start plus one period and never catches up. The target is **not** the
achieved load. Skipped-period counts include whole late periods; fractional
lateness and loop overhead also reduce rate, so skipped plus completed is not
an exact offered-count conservation identity.

| Variant | Actual writer k/s | Reader M/s | Skipped whole periods | Process CPU, s |
| --- | --- | --- | --- | --- |
| Cut SC | 86.271 [78.842, 91.060] | 51.130 [50.864, 51.253] | 11075 [6233, 18799] | 4.134 [4.130, 4.139] |
| Cut Release | 86.900 [86.825, 91.189] | 59.797 [59.046, 62.538] | 10515 [6238, 10533] | 4.136 [4.130, 4.137] |
| ArcSwap | 88.187 [88.133, 88.542] | 18.063 [17.329, 18.245] | 9995 [9535, 10049] | 4.061 [4.040, 4.084] |
| RwLock + Arc | 70.928 [68.775, 72.138] | 6.688 [6.579, 6.890] | 26385 [25335, 28161] | 3.424 [3.366, 3.459] |


Separate latency processes:

| Variant | Actual writer k/s | Reader P99.9, ns | Writer P50, ns | Writer P99, ns | Writer P99.9, ns |
| --- | --- | --- | --- | --- | --- |
| Cut SC | 88.890 [87.595, 89.114] | 752 [739, 763] | 1208 [1208, 1215] | 21979 [21032, 22350] | 68317 [67659, 70247] |
| Cut Release | 88.296 [85.997, 90.414] | 718 [649, 732] | 1195 [1163, 1197] | 22065 [21305, 22602] | 65958 [55840, 68841] |
| ArcSwap | 89.502 [86.742, 90.930] | 1610 [1374, 1819] | 3256 [3198, 3383] | 11989 [11951, 12609] | 70811 [63837, 85625] |
| RwLock + Arc | 71.374 [64.560, 79.007] | 27702 [27350, 28775] | 3620 [3515, 3766] | 73974 [68194, 86318] | 294380 [223003, 697301] |

Candidate and ArcSwap latency-pass writer medians are approximately 88–90k/s,
which is a much closer comparison than their separate saturated maxima. It
still does not guarantee an identical write-arrival trace. RwLock achieves
only 71.374k/s median and therefore is not a matched-load control at 100k/s.
Latency-pass skipped-period medians [ranges] are SC 8,457 [8,256, 9,795],
Release 9,111 [6,839, 11,423], ArcSwap 8,839 [7,280, 11,392], and RwLock
25,797 [18,396, 33,124]. All actual pressures remain in raw evidence.

The candidate's point-reader rate and reader P99.9 are favorable at the
roughly similar candidate/Arc write rates. However, candidate write P99 is
**21,979/22,065ns**, versus ArcSwap **11,989ns**, despite a better median write
service time. Candidate P99.9 is close to ArcSwap with overlapping ranges.
The write-latency sample excludes the pacer's waiting time; it is a service
measurement, not an arrival-to-completion SLO or an open-loop queueing bound.
The spin pacer itself consumes CPU, and the process CPU column charges it.

## 3. Collection placement: charge final drain, native destruction and CPU

All payloads are 4096 bytes. These comparisons keep the SC candidate binary
fixed. `inline64` moves the sole collector capability into the sole writer
and collects after each 64th successful write. It changes **both placement
and batching**. The control is a discriminator for whether the background
path's cost is unavoidable; it does not isolate allocator locality and is not
a tuned threshold promoted to a new algorithm.

The next table includes every placement condition. Completed rate divides
successful writes by the complete lifecycle interval; it never credits
writes whose remaining native retirement is omitted from that interval.

| Condition | Policy | Writer window k/s | Completed writer k/s | Lifecycle, ms | Process wall, s | Process CPU, s |
| --- | --- | --- | --- | --- | --- | --- |
| 8 keys, 0R/1W | Cut SC background | 88.509 [54.105, 92.773] | 82.391 [52.261, 88.195] | 1052.038 [1035.418, 1074.492] | 1.074 [1.041, 1.093] | 1.172 [1.123, 1.196] |
| 8 keys, 0R/1W | Cut SC inline64 | 1760.044 [1736.073, 1805.096] | 1755.156 [1731.687, 1800.329] | 1002.652 [1002.537, 1002.796] | 1.008 [1.007, 1.009] | 1.062 [1.059, 1.064] |
| 8 keys, 0R/1W | ArcSwap | 2470.994 [2425.279, 2484.699] | 2463.886 [2418.767, 2476.200] | 1002.890 [1002.693, 1003.434] | 1.008 [1.007, 1.011] | 1.059 [1.059, 1.060] |
| 8 keys, 0R/1W | RwLock + Arc | 3038.984 [3023.556, 3200.363] | 3029.317 [3016.710, 3193.065] | 1002.287 [1002.273, 1003.194] | 1.006 [1.006, 1.009] | 1.063 [1.055, 1.071] |
| 64 keys, 0R/1W | Cut SC background | 62.427 [43.868, 83.018] | 60.919 [42.918, 79.867] | 1025.105 [1022.599, 1039.531] | 1.041 [1.036, 1.060] | 1.146 [1.113, 1.181] |
| 64 keys, 0R/1W | Cut SC inline64 | 977.598 [965.263, 985.441] | 975.139 [959.724, 983.236] | 1002.524 [1002.275, 1005.773] | 1.007 [1.007, 1.018] | 1.063 [1.060, 1.065] |
| 64 keys, 0R/1W | ArcSwap | 625.350 [552.494, 642.881] | 623.363 [550.478, 640.736] | 1003.395 [1003.203, 1003.723] | 1.010 [1.008, 1.013] | 1.062 [1.062, 1.068] |
| 64 keys, 0R/1W | RwLock + Arc | 675.494 [651.490, 682.857] | 673.446 [644.201, 680.778] | 1003.064 [1003.056, 1011.336] | 1.018 [1.008, 1.028] | 1.067 [1.058, 1.072] |
| 64 keys, 3R/1W | Cut SC background | 133.158 [104.137, 163.475] | 127.964 [98.937, 156.392] | 1045.987 [1040.920, 1053.111] | 1.059 [1.054, 1.069] | 4.215 [4.082, 4.280] |
| 64 keys, 3R/1W | Cut SC inline64 | 436.093 [221.981, 509.400] | 433.914 [220.258, 505.373] | 1007.837 [1005.028, 1008.871] | 1.014 [1.012, 1.017] | 4.052 [3.350, 4.066] |
| 64 keys, 3R/1W | ArcSwap | 288.552 [241.998, 298.752] | 286.772 [240.646, 296.644] | 1006.234 [1005.625, 1010.126] | 1.018 [1.012, 1.024] | 4.035 [4.035, 4.049] |
| 64 keys, 3R/1W | RwLock + Arc | 189.771 [179.946, 209.836] | 188.487 [178.824, 208.436] | 1006.734 [1006.307, 1006.836] | 1.014 [1.012, 1.015] | 3.349 [3.146, 3.410] |

At **eight keys**, lifecycle-inclusive inline64 throughput is **21.303×**
the background result, but only **0.712× ArcSwap** and **0.579× RwLock**.
It still loses the small-directory pure-write comparison. At **64 keys**,
inline64 is **16.007×** background, **1.564× ArcSwap** and **1.448× RwLock**.
Those are ratios of the displayed median rates, not medians of paired ratios.
The latter is evidence of a complete-path benefit under the matched O(N)
immutable-directory representation, not merely delayed free work.

CPU accounting agrees that the improvement is not bought by an unreported
collector CPU bill. For eight-key pure writes, median total process CPU per
completed write is 13,508.540ns for background, 601.487ns for inline64,
428.553ns for ArcSwap and 349.697ns for RwLock. At 64 keys the corresponding
values are 18,350.404ns, 1,087.080ns, 1,697.528ns and 1,586.550ns. These are
computed per process and then aggregated, and include setup/reporting costs.
Mixed-workload CPU cannot be attributed to writes alone because readers do
substantial work.

### Every-write tails reveal the batching cost

Inline collection is inside the 64th write's sampled service interval. Every
write is sampled, so the periodic batch is neither missed nor overrepresented
by a 1/4 sampler. These are separate latency processes; the final column keeps
their achieved write rate visible.

| Condition | Policy | Writer P50, ns | Writer P99, ns | Writer P99.9, ns | Latency-pass writer k/s |
| --- | --- | --- | --- | --- | --- |
| 8 keys, 0R/1W | Cut SC background | 7844 [2963, 10847] | 62385 [52341, 66045] | 168996 [138986, 183012] | 82.560 [66.234, 119.451] |
| 8 keys, 0R/1W | Cut SC inline64 | 374 [367, 375] | 7361 [7213, 7384] | 26858 [23044, 28398] | 1558.688 [1506.509, 1581.621] |
| 8 keys, 0R/1W | ArcSwap | 362 [360, 367] | 579 [579, 599] | 13466 [10878, 18384] | 2024.788 [1956.612, 2053.718] |
| 8 keys, 0R/1W | RwLock + Arc | 275 [274, 296] | 444 [442, 461] | 9150 [8594, 9843] | 2618.030 [2547.598, 2648.244] |
| 64 keys, 0R/1W | Cut SC background | 3898 [3479, 4196] | 63853 [61242, 74215] | 185674 [166980, 310941] | 95.134 [82.777, 98.283] |
| 64 keys, 0R/1W | Cut SC inline64 | 771 [764, 771] | 9544 [9543, 9596] | 43754 [42946, 48288] | 837.448 [773.171, 839.978] |
| 64 keys, 0R/1W | ArcSwap | 1299 [1297, 1328] | 3365 [3361, 3692] | 50626 [45065, 53004] | 584.853 [579.053, 617.767] |
| 64 keys, 0R/1W | RwLock + Arc | 1207 [1203, 1301] | 3187 [3171, 3737] | 51932 [42560, 54749] | 633.760 [606.953, 661.509] |
| 64 keys, 3R/1W | Cut SC background | 3230 [2986, 3237] | 41826 [38017, 52826] | 192760 [156012, 200378] | 130.466 [127.166, 133.374] |
| 64 keys, 3R/1W | Cut SC inline64 | 1589 [1555, 1830] | 23548 [23418, 30538] | 53997 [53749, 101966] | 451.471 [253.266, 453.322] |
| 64 keys, 3R/1W | ArcSwap | 2767 [2418, 2780] | 11647 [10664, 15518] | 69583 [62265, 72503] | 266.120 [266.119, 293.001] |
| 64 keys, 3R/1W | RwLock + Arc | 3453 [2974, 3544] | 46926 [39758, 49784] | 180834 [175843, 307465] | 164.007 [160.984, 190.378] |

The strongest negative is eight-key inline64: writer **P99 7,361ns** versus
**579ns** for ArcSwap and **444ns** for RwLock; **P99.9 26,858ns** versus
**13,466ns** and **9,150ns**. At 64 keys inline64 still has a worse P99
(**9,544ns** versus **3,365/3,187ns**) even while winning lifecycle throughput.
Its 64-key P99.9 median is lower, with overlapping ranges. A throughput
improvement and a periodic tail penalty coexist.

### Mixed-reader tradeoff

| 64 keys, 4096B, 3R/1W | Throughput reader M/s | Reader P99.9, ns | Latency-pass writer k/s |
| --- | --- | --- | --- |
| Cut SC background | 39.731 [35.912, 41.792] | 965 [947, 990] | 130.466 [127.166, 133.374] |
| Cut SC inline64 | 31.942 [24.149, 33.740] | 875 [840, 1594] | 451.471 [253.266, 453.322] |
| ArcSwap | 13.550 [13.345, 14.145] | 6275 [4141, 7285] | 266.120 [266.119, 293.001] |
| RwLock + Arc | 4.813 [4.538, 4.834] | 43224 [42943, 47610] | 164.007 [160.984, 190.378] |

Inline64's median completed writer rate is 1.513× ArcSwap here, but its
**220.258k/s** low run is below ArcSwap's entire **240.646–296.644k/s** range.
There is no all-run dominance. Inline candidate reader throughput is lower
than background while it handles many more writes. Its reader P99.9 range
also reaches 1,594ns, above all background candidate runs. The changes in
achieved write pressure prevent a fixed-load reader-cost attribution.

### Final drain, Domain drop and observed backlog

These candidate-only collector timings are elapsed time inside the actual
collector, not CPU time. Baseline destruction occurs through normal Arc
release; their auxiliary no-op collector records are not a measurement of
zero baseline reclamation or zero live-memory backlog.

| Condition | Policy | Online collect, ms | Final drain, ms | Domain drop, ms |
| --- | --- | --- | --- | --- |
| 8 keys, 0R/1W | background | 1011.921 [1006.363, 1023.003] | 35.653 [20.202, 47.632] | 0.001 [0.001, 5.343] |
| 8 keys, 0R/1W | inline64 | 295.891 [294.827, 297.857] | 0.003 [0.001, 0.008] | 0.001 [0.001, 0.001] |
| 64 keys, 0R/1W | background | 1006.974 [1006.295, 1014.879] | 11.974 [2.828, 26.452] | 0.011 [0.010, 0.011] |
| 64 keys, 0R/1W | inline64 | 163.422 [159.995, 165.195] | 0.006 [0.004, 0.008] | 0.016 [0.011, 1.020] |
| 64 keys, 3R/1W | background | 1012.173 [953.705, 1029.328] | 7.613 [2.376, 18.077] | 0.284 [0.043, 13.132] |
| 64 keys, 3R/1W | inline64 | 201.849 [189.430, 236.469] | 0.015 [0.007, 0.019] | 0.011 [0.011, 0.011] |


| Condition | Policy | Maximum observed pending views | Maximum observed retained views | Maximum observed retained objects |
| --- | --- | --- | --- | --- |
| 8 keys, 0R/1W | background | 60135 [33285, 72955] | 0 [0, 0] | 7 [7, 7] |
| 8 keys, 0R/1W | inline64 | 64 [64, 64] | 0 [0, 0] | 7 [7, 7] |
| 64 keys, 0R/1W | background | 28677 [18872, 33555] | 0 [0, 0] | 63 [63, 63] |
| 64 keys, 0R/1W | inline64 | 64 [64, 64] | 0 [0, 0] | 63 [63, 63] |
| 64 keys, 3R/1W | background | 34827 [19431, 53237] | 0 [0, 1] | 63 [63, 64] |
| 64 keys, 3R/1W | inline64 | 67 [67, 67] | 3 [3, 3] | 66 [66, 66] |

The eight-key background final drain is **35.653ms** median, up to
47.632ms, in addition to online collection extending beyond the one-second
writer window. Inline64 reduces the observed before-pass view backlog from
tens of thousands to 64 in these pure-write runs. The improvement survives
both lifecycle completion and total CPU accounting, so the original 4KiB
regression cannot be defended as a compulsory per-publication synchronization
cost of this model.

These are **collector-observation maxima**. Pending views count the collector's
owned retained views plus a newly detached chain; the uncut live chain can
grow between observations. Retained objects count survivors after a pass,
not all newly allocated objects waiting inside an unprocessed chain. These
fields therefore cannot be called continuous peak native allocation or an
RSS bound. The fixed batch constrains this specific single-writer schedule;
it is not a general multi-writer progress or memory-bound result.

## 4. Native ownership under held guards: exact support, matching Arc controls

The separate `results/lifecycle.json` contains four successful processes and
24 phase rows. Its two bound source files match the same frozen source commit;
its available binary SHA-256 is
`da5e80e93bb1bb52deebe33d2f8cb9efbae57e34434d1c37c4df3e7d04e6e5fd`.
It creates 64 non-Clone native payloads of 16KiB and publishes 32 full-map
replacements, for **2,112 total constructions**. Four selected point guards
or one whole-snapshot guard remain live through all updates. This is sequential
publication with live guards, not an additional concurrent schedule test.
Native creation/destruction counters are instrumentation; the payload pages
are really initialized and old values checked after every publication.

| Backend | Held rights | Live after updates | Live payload KiB | Drops after updates | Held RSS KiB | Held PSS KiB | Pressure RSS increment KiB | RSS after all released KiB |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Cut Release | point | 68 | 1088 | 2044 | 3272 | 2648 | 65540 | 3272 |
| Cut Release | root | 128 | 2048 | 1984 | 4208 | 3584 | 65540 | 4208 |
| ArcSwap | point | 68 | 1088 | 2044 | 3240 | 2620 | 65540 | 3240 |
| ArcSwap | root | 128 | 2048 | 1984 | 4164 | 3544 | 65540 | 4164 |

Point guards retain **64 current + 4 old** payloads. A whole snapshot retains
**64 current + 64 old** payloads. Both candidate and ArcSwap exhibit the same
support count. Releasing guards leaves 64 live objects; dropping the domain
leaves zero by the counters, with **2,112 constructions reconciled to 2,112
native destructor calls**. These aggregate counters alone do not identify each
object; individual ownership/safety remains covered by separate tests and
proof review. The candidate
has demonstrated this permission/ownership behavior without payload Arc
ownership in its library path, but the experiment establishes **no smaller
semantic retention requirement than the matched Arc controls**.

Touching a separate 64MiB buffer increases observed RSS by 65,540KiB. Native
objects can all be destroyed while that pressure allocation remains live;
after releasing the buffer, process RSS stays above its initial baseline due
to allocator/process residency. A correct native destructor count is not a
promise that pages immediately return to the OS. RSS/PSS figures here are
single sequential observations, not statistical memory-performance results,
and do not establish forced paging or a physical-memory isolation guarantee.

## What the evidence resolves, and what remains

The C2 experiments reject the claim that the observed C1 4KiB background
regression is a mandatory cost of non-Clone native ownership plus atomic
publication. An already permitted change in placement/batching removes most
of it while charging all final work. They also reject the necessity of three
SC read-side stores for this certificate protocol. Neither conclusion is a
general lower-bound theorem: the collection result changes several mechanisms
at once, and the ordering result depends on the separate safety argument.

The remaining costs are concrete: immutable O(N) descriptor rebuilding,
allocation/destruction, collector scans, publication arbitration, the one SC
announcement, and physical support for outstanding query rights. The
8-key deficit and write-tail penalties keep the search focused on those
complete paths. C2 contains no concurrent-writer experiment beyond C1, no
persistent durability protocol and no dynamic participant expansion result.
Those limitations cannot be solved by relabeling this discriminator as a
finished engine.

Further scope limits:

- Raw latency samples were not saved. The audit checks quantile monotonicity,
  exact emitted-output hashes and aggregation across runs; it cannot independently
  reconstruct each per-run quantile from raw samples.
- Three repetitions and rotated ordering are exploratory. Four-variant cases
  occupy only three of four possible order positions across those repeats.
  Preserve every reversal and range; no rare-tail or service-level guarantee follows.
- The host is a shared x86_64 guest. Exposed affinity succeeds, but physical
  reservation/topology/NUMA and PMU events are unavailable. No coherence-traffic,
  instruction-retirement or isolated hardware-cycle claim follows.
- Lifecycle CPU includes initialization and harness work; collector-call time
  is wall time. Baseline and candidate ownership bookkeeping differ by design,
  and process hash seeds/allocator placements are not exactly paired.

Immutable raw files: `results/followup/receipt.json`, `runs.csv`, `summary.csv`
and `results/lifecycle.json`. Derived review files: `results/followup/audit.json`
and `scripts/audit_followup.py`. No C1 or C2 raw evidence was changed and no new
benchmarks were run for this audit.
