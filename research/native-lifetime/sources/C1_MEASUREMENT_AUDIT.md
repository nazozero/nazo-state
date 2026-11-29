# C1 complete native-path measurement audit

## Evidence and verdict

Fixed source: `eaf4386f2fa3b5464b5caf9ff39373c3ba1d147b`.
Binary SHA-256: `7ff6057f87f34bddf057d818881c235873270de5f907153d72f3626e4c4abb78`.
The declared campaign completed in **129.1136 seconds**: **576 processes**,
**1,728 raw role rows**, **576 summary rows**, three repetitions of every
backend/condition/pass. `scripts/audit_campaign.py` independently recomputes
all **24,120 nonempty summary numeric cells** from the raw CSV. Raw/summary
hashes match the receipt; every process succeeded and every recorded affinity
and final semantic check passed. See `results/c1-audit.json`.

The audit accepts exploratory measurements for this scoped immutable native
map. It rejects a general native-engine performance victory. The candidate
has a strong mixed reader/writer signal in several conditions, but a severe
**4KiB pure-write regression and substantial final reclamation work**. These
costs require investigation before a complete-path advantage can be claimed.
The audit script is separate from the aggregation script, but both were written
by this measurement agent; the source/theory reviews are separate agents.

Additional conservation check: all **192 candidate runs**, including both
measurement passes, reclaimed exactly one old View and one native object per
successful measured write after their final collection. Final pending Views
were zero; final retained native owners were exactly `N−1`, the unchanged/current
objects whose birth Views had been retired. These remaining owners are still
needed by the current map. Thus the visible final accounting does not discard
unreclaimed old versions, although reclamation can extend beyond the write window.

## Interpretation of tables

Tables use medians with the full three-run min/max range. They are not confidence
intervals. Single-reader or single-writer nanoseconds below are inverses of
unsampled single-thread operation rates; they include the benchmark loop and
amortized duration checks. Multi-reader rates are aggregate throughput, never
individual read latency. Samples come from a **different latency process**;
its actual write rate is reported when discussing tail differences.

Every writer targets the same exact key 0. Each successful logical update may
include failed conditional proposals; failure costs are paid. The complete
path allocates and touches one native payload, clones/copies/rebuilds a sorted
cached-hash directory, conditionally publishes, and participates in reclamation.
Metadata rebuilding is O(N); this is a matched representation experiment, not
a claim about mature mutable-map algorithms. Payloads are non-Clone and retain
unchanged native identity. The three variants preserve the same point-guard or
whole-snapshot rights for the relevant track.

## Read-only point and snapshot paths

Each condition is one reader and no writer. Point reads release old-layout
rights before reading the selected native object. Whole snapshots retain those
rights through visiting every member. Candidate point reads execute three
slot xchg instructions, and whole snapshots two, on a successful no-retry path
in the inspected x86 binary. ArcSwap's guard/debt mechanism remains a strong
baseline; no RMW-free-read claim is made.

### Point reads: amortized ns per call

| Keys | Payload bytes | Cut SC | ArcSwap | RwLock + Arc |
|---:|---:|---:|---:|---:|
| 8 | 64 | 52.38 [50.93, 56.78] | 72.45 [56.31, 75.21] | 55.25 [55.11, 67.11] |
| 8 | 4096 | 53.52 [38.99, 64.17] | 60.85 [59.68, 71.81] | 58.13 [56.81, 58.37] |
| 64 | 64 | 70.74 [41.22, 72.01] | 69.87 [48.14, 70.89] | 58.22 [45.34, 84.89] |
| 64 | 4096 | 71.62 [61.81, 76.90] | 75.95 [69.17, 87.79] | 66.45 [65.64, 76.84] |
| 1024 | 64 | 78.66 [55.59, 87.78] | 98.31 [80.25, 133.09] | 95.72 [85.40, 96.92] |
| 1024 | 4096 | 109.81 [98.22, 141.21] | 117.42 [102.92, 127.34] | 117.63 [109.92, 151.18] |

### Snapshot reads: amortized ns per call

| Keys | Payload bytes | Cut SC | ArcSwap | RwLock + Arc |
|---:|---:|---:|---:|---:|
| 8 | 64 | 45.06 [36.06, 53.32] | 40.28 [39.42, 45.96] | 53.10 [49.70, 58.99] |
| 8 | 4096 | 41.65 [38.43, 51.67] | 51.53 [46.83, 53.45] | 55.95 [50.78, 63.43] |
| 64 | 64 | 241.55 [189.16, 258.96] | 243.89 [190.43, 255.23] | 287.64 [192.19, 288.76] |
| 64 | 4096 | 311.07 [242.84, 329.40] | 204.12 [197.11, 320.45] | 279.34 [216.51, 321.76] |
| 1024 | 64 | 4538.65 [3056.33, 4674.05] | 5754.05 [3212.22, 6096.49] | 3678.70 [3187.33, 4022.32] |
| 1024 | 4096 | 4762.59 [4501.04, 4808.74] | 5432.31 [4889.08, 6081.18] | 6301.16 [6167.84, 6400.23] |

The read-only result is mixed. At 64 keys/64B, candidate point-read median is
70.74ns versus ArcSwap 69.87ns and RwLock 58.22ns. At 64 keys/4096B, whole
snapshots cost 311.07ns versus ArcSwap 204.12ns. Small winning cases have broad
ranges, different hash seeds and allocator placement. Full-state scans largely
pay ordinary traversal, locality and payload-access costs; a narrower lifetime
certificate does not remove those costs.

## Full single-writer path and retirement tail

These conditions have one writer and no measured reader. The candidate still
has its dedicated collector, whereas controls normally destroy Arc state in
their write path.

| Keys | Payload bytes | Cut SC ns/update | ArcSwap ns/update | RwLock + Arc ns/update |
|---:|---:|---:|---:|---:|
| 8 | 64 | 633.02 [578.08, 752.84] | 381.24 [370.41, 402.35] | 282.09 [267.65, 297.47] |
| 8 | 4096 | 18733.56 [7456.39, 26663.90] | 450.78 [424.90, 504.22] | 352.72 [337.16, 393.57] |
| 64 | 64 | 2457.49 [2214.45, 5719.13] | 1933.00 [1877.09, 1950.16] | 1711.41 [1709.89, 1982.96] |
| 64 | 4096 | 21428.92 [11488.24, 27826.24] | 1790.45 [1749.49, 1966.33] | 1788.19 [1762.17, 1898.63] |
| 1024 | 64 | 15718.41 [15552.87, 16606.02] | 30039.56 [28773.63, 32662.38] | 33292.13 [28217.32, 33357.02] |
| 1024 | 4096 | 18831.24 [17206.34, 19302.55] | 30179.49 [28550.50, 31924.33] | 33228.07 [29933.33, 35739.60] |

The **8-key, 4096B** candidate takes **18,733.56ns/update**, with a very wide
7,456.39–26,663.90ns range, versus ArcSwap **450.78ns** and RwLock **352.72ns**.
The **64-key, 4096B** result similarly regresses to **21,428.92ns**, versus
ArcSwap **1,790.45ns**. This is not explained by scalar atomics alone. It puts
native allocation, cross-thread destruction, collector service and retained
memory on the next hypothesis list. The campaign does not by itself identify
which one causes the regression.

At 1024 keys, removal of per-entry Arc bookkeeping during O(N) rebuilding has
a favorable signal: candidate 15,718.41ns versus ArcSwap 30,039.56ns for 64B
payloads, and 18,831.24ns versus 30,179.49ns for 4096B. This is conditional on
both implementations rebuilding the entire immutable directory; it does not
establish superiority to a different updateable representation.

### Collector service and final drain, throughput pass

Collection time is elapsed time spent inside collect calls, **not thread CPU
time**. A collect call can continue after the writer finishes its 180ms window.
The runner also records whole-process CPU and wall time, including these tails.

| Keys | Payload bytes | Online collect median, ms | Final drain median, ms |
|---:|---:|---:|---:|
| 8 | 64 | 224.1059 | 55.4201 |
| 8 | 4096 | 182.2770 | 3.8914 |
| 64 | 64 | 181.7251 | 19.2689 |
| 64 | 4096 | 182.0883 | 0.1532 |
| 1024 | 64 | 38.1716 | 0.0610 |
| 1024 | 4096 | 54.2720 | 0.0414 |

For **8 keys/64B**, online collection totals **224.11ms** and the final drain
alone has a **55.42ms median**. Therefore writer-window throughput is not a
steady-state lifecycle-completion rate. The original raw fields and process
receipts retain this cost rather than attributing delayed destruction to zero.
A targeted follow-up should compare collection placement and charge final
completion, not merely reduce SC stores on the read path.

## Conflicting writers and three point readers

The following rows use 64B payloads. W/R rates are from the unsampled throughput
process. The last two columns are from the separate latency process: its actual
writer rate and the reader P99.9. Rates are millions of completed calls/s.
All backends are saturated, so write pressure differs.

| Keys | Writers | Backend | Throughput W / R, M/s | Latency-pass W, M/s | Reader P99.9 ns [min,max] |
|---:|---:|---|---:|---:|---:|
| 8 | 1 | cut | 0.7110 / 38.101 | 0.4846 | 742 [632,841] |
| 8 | 1 | arc_swap | 0.5369 / 11.761 | 0.5419 | 16535 [3476,16936] |
| 8 | 1 | rwlock_arc | 0.3396 / 4.651 | 0.3454 | 37663 [29394,45602] |
| 8 | 2 | cut | 1.0221 / 30.662 | 1.0353 | 765 [659,773] |
| 8 | 2 | arc_swap | 0.7704 / 10.138 | 0.7976 | 7098 [2494,17253] |
| 8 | 2 | rwlock_arc | 0.4021 / 2.991 | 0.3701 | 77489 [77009,89875] |
| 8 | 4 | cut | 0.8714 / 16.137 | 0.8276 | 2508 [1694,6241] |
| 8 | 4 | arc_swap | 0.3604 / 7.181 | 0.3585 | 16901 [16208,22890] |
| 8 | 4 | rwlock_arc | 0.3298 / 1.940 | 0.3487 | 115714 [90041,150767] |
| 64 | 1 | cut | 0.3385 / 34.731 | 0.3031 | 848 [824,881] |
| 64 | 1 | arc_swap | 0.2572 / 11.509 | 0.2772 | 4116 [3351,5628] |
| 64 | 1 | rwlock_arc | 0.1830 / 4.313 | 0.1846 | 35599 [29611,59721] |
| 64 | 2 | cut | 0.4504 / 27.677 | 0.4650 | 975 [964,1204] |
| 64 | 2 | arc_swap | 0.3370 / 9.877 | 0.3323 | 1450 [1263,5555] |
| 64 | 2 | rwlock_arc | 0.1321 / 2.830 | 0.1281 | 68024 [60129,75144] |
| 64 | 4 | cut | 0.4142 / 19.075 | 0.4178 | 2297 [1634,2304] |
| 64 | 4 | arc_swap | 0.1002 / 9.314 | 0.1095 | 2040 [1797,17024] |
| 64 | 4 | rwlock_arc | 0.0957 / 2.391 | 0.0994 | 77479 [65972,148136] |
| 1024 | 1 | cut | 0.0721 / 18.958 | 0.0724 | 1089 [1055,1093] |
| 1024 | 1 | arc_swap | 0.0401 / 9.198 | 0.0397 | 1611 [1455,9758] |
| 1024 | 1 | rwlock_arc | 0.0315 / 5.310 | 0.0308 | 27538 [20596,37207] |
| 1024 | 2 | cut | 0.0542 / 24.663 | 0.0536 | 1062 [1032,1110] |
| 1024 | 2 | arc_swap | 0.0353 / 10.442 | 0.0341 | 1355 [1258,2292] |
| 1024 | 2 | rwlock_arc | 0.0253 / 5.205 | 0.0222 | 36997 [36125,39299] |
| 1024 | 4 | cut | 0.0512 / 26.899 | 0.0503 | 1819 [1593,1893] |
| 1024 | 4 | arc_swap | 0.0185 / 10.006 | 0.0179 | 4316 [2869,5614] |
| 1024 | 4 | rwlock_arc | 0.0135 / 3.867 | 0.0150 | 44908 [40161,55483] |

The candidate's reader and writer rates are jointly higher in these tested
mixed conditions, including larger maps. This is a meaningful hypothesis about
paid native ownership paths, but it includes a separate collector and different
actual write pressures; it is not a pure coherence experiment or a complete
resource-normalized engine claim.

A tail reversal remains visible: at **64 keys/4 writers**, candidate reader
P99.9 is **2,297ns** versus ArcSwap **2,040ns**. The candidate latency-pass
writer rate is also much higher (0.4178M/s versus 0.1095M/s), so this does not
prove a fixed-load disadvantage either. It is evidence against a claim of
unconditional tail dominance. All three-run ranges are kept.

Failed proposals remain a material cost. At 1024 keys/4 writers, the ratio of
median failed proposals to median successful writes is approximately **2.428**
for the candidate, **1.080** for ArcSwap and **1.112** for RwLock. These are
ratios of the displayed per-run medians, not a median of per-run retry ratios.
They show that removing the writer mutex does not eliminate contention or
rebuilding wasted proposals. Throughput was not computed from attempts.

## Limits and next discriminators

- The smallest nonempty sample count, every raw quantile and the full condition
  matrix remain available; short-window P99.9 is not an SLO or a rare-tail bound.
- Mixed snapshot and 4096B conditions remain in the complete CSV even when not
  included in the compact tables above. No unfavorable condition was removed.
- Different RandomState seeds and physical placements, three repetitions,
  shared guest scheduling and unavailable PMU constrain attribution. CPU model
  and successful vCPU affinity do not establish exclusive physical cores.
- The native correctness stress and finite lifetime models address different
  obligations from these timings. Neither finite smoke nor benchmark success
  proves all Rust weak-memory behaviors.

The next limited experiments should keep the SC source/control, test the
independently proved Release narrowing/return change, and compare background
versus writer-local collection for the severe 4096B pure-write counterexample.
A matched achieved-write-rate tail test must retain actual rates and dropped
pacing opportunities. An improvement of scalar publication alone cannot close
the complete native-lifetime cost gap exposed here.
