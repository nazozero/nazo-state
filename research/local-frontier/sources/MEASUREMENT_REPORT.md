# Round-six native campaign: measured result and boundaries

This report covers the complete frozen 14-condition experiment. The strongest
measured opportunity is cheap read admission without a shared reader-counter
RMW: even the simpler **Scoped** variant is much faster for concurrent reads of
one hot key. The native-node design does **not** justify replacing the ordinary
Baseline: Baseline wins pure writes and both roles of the ordinary 1,024-key
mixed-disjoint workload. Projected borrowing adds a useful progress capability
for paused reader callbacks, but these short callbacks do not establish a performance
need for it. Retain the simpler existing implementation unless a narrower
application-specific requirement is demonstrated.

## Evidence and scope

- Frozen source: `e6365ab504eba8e254b7bf10d09a447700c22b2b`.
- Measured ELF SHA-256: `66f9b6ea96909a8e859904441d9beea75f978a6da4c4d9468482a3b8a2134608`.
- Raw SHA-256: `eb4eb48f69cdcec1d54cbb50d725cf34b106ff4bf4ee081af68a1970a1d377c2`.
- Summary SHA-256: `b976440af1b372dd5bc5e1060904a5a1fc77f15af0906d5056fbc9d2780e4b4c`.
- Rust 1.100.0, Edition 2024, one release executable for all four backends.
- All **336 processes / 1,008 role rows** completed; elapsed campaign time
  **150.858 seconds**. Three repeats, separate throughput/latency processes,
  400 ms requested common windows. No discarded, replaced, or retried run.
- `../results/campaign/receipt.json` binds source, binary, configuration and
  environment; `raw.jsonl` retains exact stdout and process metadata;
  `summary.csv` retains every median/minimum/maximum. `audit.json` verifies
  336 stdout hashes, 15 frozen source hashes, all semantic row equations,
  22,428 numerical summary cells and 3,780 empty cells.

The benchmark and this report share an author. Its arithmetic audit uses a
separate implementation from the runner, but that fact alone is not an
independent-researcher review. The separate `../review/` records provide that
review; neither arithmetic audit proves the unsafe protocol.

`Projected` and `Scoped` use per-participant reader slots. `Layout lock` is a
parking_lot RwLock over the same native-node directory as those two variants.
`Baseline` is the actual repository Store with inline values. Every overwrite
in the first three variants allocates an additional 72-byte Node, whereas the
Baseline does not. The same-layout lock isolates protocol under the node
layout; it is not claimed to be the minimum-cost ordinary lock layout.

All values are non-Clone native Vec/String objects, not scalar tickets. Every
write allocates and fully fills a 64-byte or 4-KiB Vec and a String, reads the
previous version, installs a new value and synchronously destroys the old one.
Read callbacks load actual Vec and String data and validate their relation to
the version. Compiler/ELF checks are in `ELF_REVIEW.md`. Initial map population
and 32-operation-per-worker warmup occur before the timed operation window;
process CPU/wall includes them. Setup is not silently claimed as timed work.

## Complete throughput result

Each cell is **reader / writer million completed operations per second**, the
median of three unsampled throughput processes. A dash is an absent role.
Paired operations count one atomic two-key transaction, not two point calls.
See the frozen `../EXPERIMENTS.md` for exact key selection and workload semantics.

| Condition | Projected R / W | Scoped R / W | Layout lock R / W | Baseline R / W |
|---|---:|---:|---:|---:|
| read64 | 67.080 / — | 69.588 / — | 49.129 / — | 44.375 / — |
| read1024 | 116.494 / — | 119.403 / — | 41.725 / — | 44.897 / — |
| read7_hot1024 | 285.847 / — | 321.667 / — | 8.916 / — | 9.082 / — |
| write1_1024 | — / 18.503 | — / 18.732 | — / 18.976 | — / 23.456 |
| disjoint4_64 | — / 58.934 | — / 57.514 | — / 61.765 | — / 79.274 |
| disjoint4_1024 | — / 61.891 | — / 59.784 | — / 65.116 | — / 84.774 |
| hot4_1024 | — / 4.155 | — / 3.991 | — / 4.638 | — / 7.038 |
| mixed3r4w_disjoint | 2.486 / 28.950 | 2.608 / 28.697 | 9.296 / 26.774 | 9.365 / 35.143 |
| mixed3r4w_large | 1.698 / 27.519 | 2.411 / 29.021 | 8.299 / 28.261 | 7.080 / 36.217 |
| mixed3r4w_hot | 0.360 / 1.761 | 0.435 / 1.633 | 3.911 / 1.433 | 3.918 / 1.906 |
| mixed3r4w_90hot | 0.379 / 1.725 | 0.373 / 1.806 | 3.052 / 1.374 | 3.326 / 1.831 |
| native4k_disjoint | 1.990 / 15.526 | 1.711 / 18.256 | 7.186 / 13.566 | 6.938 / 14.368 |
| pair_disjoint | 1.611 / 5.197 | 1.099 / 7.036 | 0.204 / 7.579 | 0.214 / 10.912 |
| pair_hot | 2.712 / 0.204 | 2.489 / 0.424 | 0.034 / 0.035 | 0.037 / 0.034 |

The result keeps every predeclared condition, including negative and unstable
cases. No average across this matrix is a defensible workload-independent
score. A fixed number of saturated reader/writer threads is not a fixed
completed-read/write ratio.

## Ranges, tails and interpretation

The following selected comparisons expose the decisions, including regressions.
Brackets are the observed **minimum–maximum of three runs**, not confidence
intervals. Rates come from throughput processes; percentiles come from separate
latency processes and must not be attributed to the throughput pass's load.

| Condition / role | Backend | Mops/s median [min–max] | P95 / P99 / P99.9 ns, medians | Minimum samples per latency run |
|---|---|---:|---:|---:|
| read7_hot1024 / reader | Projected | 285.847 [257.144–321.397] | 58 / 60 / 63 | 5,882,372 |
| read7_hot1024 / reader | Scoped | 321.667 [315.527–332.176] | 58 / 60 / 63 | 5,904,081 |
| read7_hot1024 / reader | Layout lock | 8.916 [8.229–9.423] | 2023 / 3337 / 22819 | 212,210 |
| read7_hot1024 / reader | Baseline | 9.082 [8.708–9.157] | 2269 / 4044 / 38386 | 209,040 |
| read1024 / reader | Scoped | 119.403 [115.964–124.599] | 72 / 78 / 151 | 2,311,768 |
| read1024 / reader | Baseline | 44.897 [44.609–45.200] | 227 / 314 / 457 | 985,426 |
| disjoint4_1024 / writer | Projected | 61.891 [49.200–63.365] | 104 / 119 / 197 | 10,856,016 |
| disjoint4_1024 / writer | Scoped | 59.784 [51.678–59.969] | 106 / 121 / 193 | 11,404,784 |
| disjoint4_1024 / writer | Layout lock | 65.116 [64.758–68.114] | 101 / 113 / 158 | 11,679,248 |
| disjoint4_1024 / writer | Baseline | 84.774 [83.295–86.224] | 89 / 96 / 162 | 12,560,496 |
| mixed3r4w_disjoint / reader | Scoped | 2.608 [1.147–2.647] | 1400 / 8148 / 40560 | 132,666 |
| mixed3r4w_disjoint / reader | Baseline | 9.365 [5.839–11.683] | 700 / 2025 / 16536 | 275,199 |
| mixed3r4w_disjoint / writer | Scoped | 28.697 [26.036–29.026] | 458 / 1060 / 1693 | 5,093,248 |
| mixed3r4w_disjoint / writer | Baseline | 35.143 [33.621–35.383] | 408 / 950 / 2092 | 5,988,896 |
| native4k_disjoint / reader | Scoped | 1.711 [0.590–1.909] | 1377 / 7165 / 27604 | 98,184 |
| native4k_disjoint / reader | Baseline | 6.938 [0.002–7.679] | 1001 / 2559 / 23153 | 185 |
| native4k_disjoint / writer | Scoped | 18.256 [13.965–18.300] | 827 / 1431 / 2211 | 4,219,008 |
| native4k_disjoint / writer | Baseline | 14.368 [14.250–14.928] | 739 / 1247 / 3827 | 4,177,344 |
| pair_hot / reader | Scoped | 2.489 [0.995–2.822] | 17015 / 46452 / 121137 | 35,230 |
| pair_hot / reader | Baseline | 0.037 [0.036–0.039] | 311263 / 525733 / 938245 | 851 |
| pair_hot / writer | Scoped | 0.424 [0.396–0.462] | 30765 / 73251 / 299309 | 135,344 |
| pair_hot / writer | Baseline | 0.034 [0.033–0.036] | 375981 / 647450 / 1272693 | 14,304 |

### What the observations support

1. **Read admission is an actionable narrow target.** Seven readers on one hot
   key reach 321.667 Mops/s in Scoped versus 9.082 in Baseline, with disjoint
   observed ranges. Both use about 2.8 process CPU seconds per 0.4-second
   throughput window. Scoped's result therefore is not obtained by spending
   more runnable cores on that condition. The simpler Scoped path also reaches
   119.403 versus 44.897 Mops/s with three readers sweeping 1,024 keys. Source
   inspection provides a plausible mechanism—per-reader slots avoid shared
   reader-counter RMW contention—but no PMU measurement establishes the exact
   number or cost of coherence transfers.
2. **Ordinary write cost remains a blocker.** Baseline reaches 84.774 Mops/s on
   four disjoint writers versus Scoped's 59.784 and the layout lock's 65.116.
   It also wins one-writer, 64-key disjoint and hot-write medians. It is incorrect
   to call the extra native Node mandatory for the ordinary scoped API; it is
   a representation chosen to support Projected borrowing. Removing that
   representation cost is a targeted next experiment, not a measured result
   of this campaign.
3. **Ordinary mixed throughput regresses in both roles.** On 1,024-key disjoint
   3R/4W, Scoped delivers R=2.608/W=28.697 Mops/s versus Baseline
   R=9.365/W=35.143. The reader-rate ranges and writer-rate ranges both favor
   Baseline. A lower sampled writer P99.9 in Scoped does not reverse that joint
   throughput loss. Scoped's complete-process aggregate operations per CPU
   second is also lower, 4.457 million versus 7.184 million, computed per run
   before taking the median; mixed operation mix still differs.
4. **The 4-KiB result is a tradeoff, not a general win.** Scoped's writer median
   is 18.256 Mops/s versus 14.368 for Baseline, while its reader median falls
   from Baseline's 6.938 to 1.711. Reader samples in one Baseline run are too
   sparse for a reliable P99.9 estimate. Both achieved roles and all three runs
   must remain visible.
5. **Hot paired transactions expose a separate lock-scheduling issue.** Every
   pair-read here calls the actual two-key `transaction` API, with exclusive
   acquisition even though both returned changes are Keep. Scoped reaches
   R=2.489/W=0.424 Mtransactions/s versus Baseline R=0.037/W=0.034. Both ranges
   favor Scoped; the complete-process CPU cost rises from roughly 0.5 to 2.8
   seconds, so the service-rate ratio alone is not the compute-cost ratio.
   Aggregate transactions per CPU second improve from 0.056 to 0.419 million
   as run medians, but this combines different achieved read/write mixes. The
   paired-disjoint condition instead favors Baseline writer throughput and
   Scoped reader throughput. Pair reads never exercise projection; Projected
   and Scoped use the same transaction admission protocol in these cases.
   Neither condition proves fairness or bounded wait.
6. **Projection itself has no established short-callback performance necessity.**
   Scoped is at least competitive in the favorable read-only and hot-pair
   cases. The paused-reader progress and exact-death tests establish different
   capabilities; they must not be confused with a measured need to charge the
   projected-node path to ordinary reads and writes.

### Outliers and sample limitations retained

- All 400-ms windows use a common start epoch. Observed start lag reached
  **25.891 ms**; role completion reached **504.816 ms**. The requested duration
  is not substituted for measured elapsed time in rate calculations.
- In the 16,384-key mixed condition, third-repeat reader throughput fell near
  zero in both locking controls, and the Scoped condition also had a severe
  slowdown. Scoped's final store Drop reached **137.167 ms** in one throughput
  process. Those observations remain in raw data and min/max summaries; there
  is no diagnostic evidence that cleanly separates host scheduling, allocation
  behavior and protocol effects, so this report assigns no single cause.
- The least latency-reader sample counts are **679** for Layout lock in the
  16,384-key condition, **88 / 185** for Layout lock / Baseline with 4-KiB values,
  and **613 / 851** for those controls in hot-pair transactions. An empirical
  P99.9 computed from fewer than 1,000 samples has fewer than one expected
  observation above that quantile and is not a stable tail estimate. For
  example, the 88-sample run selects an order statistic near its largest
  sample; the stored number is preserved, not promoted into an SLO claim.
- Pooled within-process reader quantiles can hide starvation of one worker.
  No per-thread latency histogram or fairness bound is claimed. The largest
  observed individual service sample was **109.529 ms** (Layout lock,
  paired-disjoint writer); this maximum is an observation, not a worst-case
  bound.

## Complete endpoints and compute accounting

Operation intervals include each successful update's native allocation,
installation and synchronous old-value destruction. There is no hidden
historical collector queue to flush. A separate lifecycle interval starts at
the common operation epoch and ends after joins, final state validation and
Store destruction. It excludes initial population, warmup and quantile sorting.
The process CPU/wall interval includes all those activities. CPU/wall metadata
is repeated beside each role in the CSV and must be counted once per process.

| Condition | Backend | Writer operation M/s | Writer lifecycle M/s | Final Drop ms median [min–max] | Process CPU s median |
|---|---|---:|---:|---:|---:|
| disjoint4_1024 | Scoped | 59.784 | 59.714 | 0.055 [0.052–0.076] | 1.608 |
| disjoint4_1024 | Baseline | 84.774 | 84.300 | 0.071 [0.070–0.123] | 1.609 |
| mixed3r4w_disjoint | Scoped | 28.697 | 28.655 | 0.083 [0.077–0.092] | 2.810 |
| mixed3r4w_disjoint | Baseline | 35.143 | 34.732 | 0.079 [0.070–0.083] | 2.478 |
| mixed3r4w_large | Scoped | 29.021 | 28.544 | 2.075 [2.029–137.167] | 2.817 |
| mixed3r4w_large | Baseline | 36.217 | 35.940 | 1.306 [1.125–7.362] | 2.442 |
| native4k_disjoint | Scoped | 18.256 | 17.943 | 0.149 [0.134–0.162] | 2.813 |
| native4k_disjoint | Baseline | 14.368 | 14.221 | 0.161 [0.128–0.317] | 2.448 |
| pair_hot | Scoped | 0.424 | 0.421 | 0.068 [0.057–0.075] | 2.810 |
| pair_hot | Baseline | 0.034 | 0.034 | 0.098 [0.090–0.414] | 0.496 |

The common epoch makes admission/scheduling delay visible in measured rates.
A full completion endpoint still matters: in the large Scoped outlier the
writer operation rate is 16.586 M/s but the lifecycle rate is only 11.325 M/s.
Retaining both endpoints prevents a final large Drop from being hidden by the
median hot-loop number.

## Practical limits and next decision

This is an exploratory experiment on one shared guest exposing nine CPUs and
reporting Xeon Platinum 8573C. Main/worker pinning succeeded, but physical core
exclusivity, NUMA placement and host co-tenancy were not verified. The PMU
cycles probe failed with ENOENT. Three repeats do not establish confidence
intervals, stable production tail probabilities or hardware-independent
scaling. Four backends rotated through three positions per condition, so order
balancing is partial. Closed-loop sampling does not model open-loop queueing.

The existing Baseline has no global Root CAS or full-map metadata rebuild in
its ordinary point path; defeating an artificial Root clone would not be a
useful result. The next small question is whether scoped distributed reader
admission can retain its hot-read gain using Baseline's inline native values,
without Node allocation, projection, historical retention or a descriptor
protocol. That question requires its own frozen executable and complete
negative controls. The present data authorize no main-branch replacement and
no universal algorithm-win claim. The earlier development smoke is preserved
only as admission evidence; its callback, fill and timing changed and its
numbers are not a before/after optimization comparison.
