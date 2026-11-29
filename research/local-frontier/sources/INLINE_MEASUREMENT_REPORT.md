# Inline scoped admission: targeted native followup

**The simpler inline implementation preserves the large read-only advantage
and removes the disjoint-write regression, but it still loses badly on mixed
reader progress.** It is a useful workload-specific research option, not a
replacement for the current default Store. Hot-writer throughput alone is also
misleading: Inline is slightly faster in elapsed time while consuming more
process CPU per completed write than Baseline.

This followup uses an existing distributed scoped-reader technique and the
Baseline-style inline value representation. This scoped path uses no projected
permissions, per-value native Nodes, exact-death waits or historical directory.
The earlier Scoped control already had no historical queue or exact-death scan;
its native Node was a representation chosen to support Projected borrowing.
Those mechanisms were not necessary for ordinary callback-scoped access. The earlier
Projected design remains evidence about paused-reader progress, not a feature
that every ordinary operation must pay for. No novelty or production-readiness
claim is made for this simpler implementation.

## Frozen evidence

- Source: `64a6e84822312dd063ddc85bf4a1267eb6d156f1`.
- Binary SHA-256: `d9fdc5d7e46efe30789135849bfeac8056955e60f23af876bda839bcd990dd71`.
- Raw SHA-256: `bc88be668ec8e79a42716d8f5abe3c3ce22c267a2fc0a46c0b950721d27d1833`.
- Summary SHA-256: `5c14c3b4819c50a4b14b3efa53cb5f7a8b1289d2390f5f911ba21adc87589462`.
- All **108 processes / 324 role rows** completed in **48.449 seconds**:
  six conditions, three backends, three repeats, separate throughput/latency
  processes, 400-ms requested common windows, seed 330602, 90-second budget.
- No failed, discarded, substituted or repeated run. The author audit verified
  108 stdout hashes, 29 source hashes, semantic equations, 7,164 numerical
  summary cells and 1,260 empty cells, plus the local measured binary hash.
- Files: `../inline-harness/results/campaign/{receipt.json,raw.jsonl,summary.csv,audit.json}`.
  The complete data bundle is approximately 301 KB. The separate reviewer
  audit and report are under `../review/`.

`Baseline` is the actual repository Store. `Scoped + Node` is the original
round-six scoped implementation over separately allocated native nodes.
`Inline scoped` keeps values in ordinary hash-table records, with distributed
reader indicators and a local TTAS writer gate. All three execute the same
non-Clone 64-byte Vec plus String callbacks in one executable. The inline
hit/overwrite machine-code path retains its two payload allocations, nonzero
full-buffer initialization and both old-payload frees, with no extra Node.
See `../inline-harness/ELF_REVIEW.md` for exact binary-bound observations.

The adapter changed Store/Client variants only. The workload/timing suffix from
`fn shard` onward is byte-for-byte identical to the earlier frozen benchmark;
the reviewer independently verified this. This does not make results across
the two executables a controlled before/after comparison. All comparisons
below are **within this followup**. The representation, implementation details
and resulting compiler layout change together; the data do not isolate every
nanosecond as the causal effect of removing one allocation.

## All six conditions, all three backends

Rates are **million completed operations per second**, median [minimum–maximum]
of three unsampled processes. Brackets are observed ranges, not confidence
intervals. Process CPU is the median complete-child CPU time in seconds,
including setup, warmup, output and teardown. A paired operation is one atomic
two-key transaction. A dash means the role was absent.

| Condition | Backend | Reader M/s [range] | Writer M/s [range] | Process CPU s |
|---|---|---:|---:|---:|
| read7_hot1024 | Baseline | 8.587 [8.210–9.195] | — | 2.810 |
| read7_hot1024 | Scoped + Node | 324.769 [324.478–329.984] | — | 2.809 |
| read7_hot1024 | Inline scoped | 358.433 [356.473–363.335] | — | 2.816 |
| read1024 | Baseline | 45.357 [41.415–47.142] | — | 1.207 |
| read1024 | Scoped + Node | 120.300 [116.249–123.291] | — | 1.203 |
| read1024 | Inline scoped | 145.605 [144.532–146.732] | — | 1.206 |
| disjoint4_1024 | Baseline | — | 82.234 [81.539–83.055] | 1.609 |
| disjoint4_1024 | Scoped + Node | — | 60.514 [59.795–61.053] | 1.608 |
| disjoint4_1024 | Inline scoped | — | 90.691 [89.768–93.110] | 1.609 |
| mixed3r4w_disjoint | Baseline | 9.540 [8.514–9.743] | 35.095 [34.885–36.536] | 2.518 |
| mixed3r4w_disjoint | Scoped + Node | 2.535 [2.171–2.645] | 29.750 [29.669–30.936] | 2.811 |
| mixed3r4w_disjoint | Inline scoped | 2.675 [2.666–2.693] | 42.323 [41.805–42.991] | 2.812 |
| hot4_1024 | Baseline | — | 6.736 [6.452–6.903] | 1.197 |
| hot4_1024 | Scoped + Node | — | 4.540 [4.219–4.695] | 1.608 |
| hot4_1024 | Inline scoped | — | 7.199 [6.862–7.365] | 1.608 |
| pair_hot | Baseline | 0.034 [0.034–0.035] | 0.036 [0.036–0.036] | 0.513 |
| pair_hot | Scoped + Node | 2.417 [2.393–2.921] | 0.215 [0.144–0.365] | 2.813 |
| pair_hot | Inline scoped | 1.801 [1.459–1.893] | 0.186 [0.185–0.213] | 2.791 |

### What changes the engineering decision

- **Hot read admission has a large, repeatable advantage in this guest.**
  Seven readers on one key reach 358.433 M/s with Inline versus 8.587 with
  Baseline, and all observed ranges are separated. The older Scoped + Node
  implementation is already fast at 324.769 M/s; projection was not required.
  Three readers sweeping 1,024 keys reach 145.605 versus 45.357 M/s. These
  conditions contain no concurrent writers, so they do not establish mixed
  reader/writer fairness.
- **Removing unnecessary native-node machinery makes the pure disjoint writer
  path competitive.** Four disjoint writers reach 90.691 M/s with Inline versus
  82.234 with Baseline and 60.514 with Scoped + Node. Complete-process CPU per
  successful write also falls, so this is not merely a different scheduling
  allocation. It does not establish a benefit for every key/payload size.
- **Mixed readers remain the concrete blocker.** With three sweeping readers
  and four disjoint writers, Inline delivers R=2.675/W=42.323 M/s versus
  Baseline R=9.540/W=35.095. The writer improvement trades against a large
  reader regression; all three reader-rate ranges are separated. Inline's
  reader P95/P99/P99.9 also worsen. Equal thread counts do not fix the achieved
  operation mix; adding both rates is not a workload-neutral score.
- **Hot writers show a CPU/latency tradeoff.** Inline's median write throughput
  rises to 7.199 from 6.736 M/s, and its median writer P99.9 falls from 47,713 to
  39,312 ns. However, its complete-process CPU time rises from 1.197 to 1.608 s
  over comparable operation windows. A throughput-only claim of lower cost
  would contradict the measured CPU endpoint.
- **Hot paired transactions remain a separate positive witness, with a
  regression against the original Scoped control.** Inline reaches
  R=1.801/W=0.186 Mtransactions/s versus Baseline R=0.034/W=0.036, but the
  original Scoped + Node control reaches R=2.417/W=0.215. All pair readers take
  the actual exclusive `transaction` path; they never use projected borrowing.
  Dynamic admission and achieved reader/writer mixes differ, so there is no
  justified single-cause attribution to payload layout or a fairness guarantee.

## Process CPU per completed operation

For the four single-role conditions, this endpoint compares like operations.
Each child contributes `process_cpu_seconds * 1e9 / completed_operations`; the
reported number is the median of those per-child values, not a ratio of two
separately aggregated medians. It includes process setup/warmup/teardown and is
not a hardware-cycle count, energy measurement or CPU frequency normalization.

| Single-role condition | Baseline CPU ns/op | Scoped + Node CPU ns/op | Inline scoped CPU ns/op |
|---|---:|---:|---:|
| read7_hot1024 | 811.445 | 21.582 | 19.643 |
| read1024 | 66.523 | 24.998 | 20.718 |
| disjoint4_1024 | 48.917 | 66.315 | 44.369 |
| hot4_1024 | 444.953 | 885.922 | 558.285 |

Inline therefore improves disjoint-write CPU cost in this run set while
**worsening hot-write CPU cost**. The large read-only reduction is also present
in CPU time, not just elapsed throughput. Mixed and paired CPU endpoints are
kept in the complete table, but per-operation totals there combine different
achieved mixes and are not a normalized replacement decision.

## Service tails and sample counts

The following medians are from the separate latency processes, which timestamp
every write and a pseudorandom approximately 1/16 subset of reads. They are not
latencies measured at the throughput table's unsampled offered loads. Samples
are pooled across workers within a process; cross-run quantiles are summarized
as three per-process values. Timer overhead remains inside measured service
intervals. The raw file preserves reduced quantiles, not individual samples.

| Condition / role | Backend | P95 ns | P99 ns | P99.9 ns [min–max] | Minimum retained samples |
|---|---|---:|---:|---:|---:|
| read7_hot1024 / reader | Baseline | 2,063 | 3,572 | 25,129 [25,108–26,475] | 210,447 |
| read7_hot1024 / reader | Scoped + Node | 58 | 61 | 66 [66–71] | 5,830,101 |
| read7_hot1024 / reader | Inline scoped | 56 | 59 | 64 [61–67] | 6,079,936 |
| read1024 / reader | Baseline | 227 | 317 | 462 [445–498] | 1,010,916 |
| read1024 / reader | Scoped + Node | 72 | 82 | 149 [144–164] | 2,311,211 |
| read1024 / reader | Inline scoped | 69 | 74 | 134 [127–167] | 2,517,313 |
| disjoint4_1024 / writer | Baseline | 88 | 95 | 128 [120–143] | 13,054,560 |
| disjoint4_1024 / writer | Scoped + Node | 103 | 114 | 160 [150–160] | 12,035,280 |
| disjoint4_1024 / writer | Inline scoped | 82 | 89 | 128 [127–129] | 13,823,120 |
| mixed3r4w_disjoint / reader | Baseline | 769 | 2,132 | 18,164 [3,192–18,330] | 312,364 |
| mixed3r4w_disjoint / reader | Scoped + Node | 1,875 | 9,251 | 39,515 [39,470–39,526] | 144,030 |
| mixed3r4w_disjoint / reader | Inline scoped | 1,909 | 7,836 | 30,252 [27,003–31,785] | 149,607 |
| mixed3r4w_disjoint / writer | Baseline | 514 | 1,053 | 2,167 [1,883–2,191] | 7,195,488 |
| mixed3r4w_disjoint / writer | Scoped + Node | 423 | 1,120 | 1,704 [1,684–1,736] | 6,709,872 |
| mixed3r4w_disjoint / writer | Inline scoped | 398 | 1,078 | 1,379 [1,370–1,540] | 7,698,640 |
| hot4_1024 / writer | Baseline | 2,529 | 17,083 | 47,713 [47,689–51,523] | 1,478,272 |
| hot4_1024 / writer | Scoped + Node | 3,851 | 13,169 | 52,807 [49,387–60,800] | 1,120,784 |
| hot4_1024 / writer | Inline scoped | 2,364 | 10,431 | 39,312 [31,177–48,871] | 1,544,016 |
| pair_hot / reader | Baseline | 292,659 | 499,839 | 1,024,836 [701,034–1,118,087] | 846 |
| pair_hot / reader | Scoped + Node | 27,952 | 59,151 | 129,764 [127,177–176,956] | 26,574 |
| pair_hot / reader | Inline scoped | 19,676 | 43,956 | 138,399 [129,775–170,867] | 29,532 |
| pair_hot / writer | Baseline | 353,454 | 611,714 | 1,003,752 [983,893–1,395,130] | 15,312 |
| pair_hot / writer | Scoped + Node | 24,664 | 65,640 | 159,246 [158,875–169,509] | 271,488 |
| pair_hot / writer | Inline scoped | 45,966 | 98,515 | 301,635 [231,391–393,420] | 114,832 |

Baseline hot-pair readers retain as few as **846 samples** in one run. Their
P99.9 is therefore a very sparse order statistic and is not a stable population
tail estimate. All other sample counts and their ranges remain in the summary.
A maximum of **14.174 ms** was observed for an Inline mixed reader; the largest
matching writer sample in that process was **14.169 ms**. There is no evidence
that separates host scheduling from protocol effects for those observations,
and neither maximum is a worst-case bound.

The highest observed start lag was **1.851 ms**. The longest role elapsed time
was **418.013 ms**, despite a 400-ms requested window. Rates use actual common-
epoch elapsed time, so start delay and finish overshoot are not hidden.
Per-role pooled samples do not prove per-thread fairness or rule out a starved
worker. Closed-loop workers do not model an independent arrival process or
external queue; no open-loop SLO follows from these percentiles.

## Native destruction and full completion endpoint

Every overwrite synchronously destroys the old native value as part of the
operation. There is no retirement queue to flush later. The separate lifecycle
endpoint starts at the operation epoch and includes worker completion/join,
final version validation and destruction of resident values. Initial map
population/warmup and final percentile sorting are outside that endpoint but
inside complete-process CPU/wall time.

| Condition | Backend | Completed writer lifecycle M/s | Final Drop microseconds median [min–max] |
|---|---|---:|---:|
| disjoint4_1024 | Baseline | 82.143 | 75.780 [74.862–134.819] |
| disjoint4_1024 | Scoped + Node | 60.464 | 65.775 [64.242–66.933] |
| disjoint4_1024 | Inline scoped | 90.592 | 73.177 [67.122–77.224] |
| mixed3r4w_disjoint | Baseline | 34.959 | 85.721 [80.158–99.015] |
| mixed3r4w_disjoint | Scoped + Node | 29.697 | 132.942 [78.967–162.136] |
| mixed3r4w_disjoint | Inline scoped | 42.276 | 57.640 [55.824–92.093] |
| hot4_1024 | Baseline | 6.729 | 103.547 [98.297–105.865] |
| hot4_1024 | Scoped + Node | 4.535 | 63.290 [62.363–67.244] |
| hot4_1024 | Inline scoped | 7.191 | 76.528 [75.907–78.453] |
| pair_hot | Baseline | 0.036 | 407.781 [100.207–473.041] |
| pair_hot | Scoped + Node | 0.215 | 80.606 [78.403–81.994] |
| pair_hot | Inline scoped | 0.185 | 318.430 [65.038–418.027] |

The largest final Drop over all followup processes is **0.473 ms**, and the
largest final-validation interval is **0.798 ms**. The lifecycle rates retain
those costs. This does not invalidate the earlier 16,384-key Scoped Drop
outlier: the targeted followup has only 1,024-key maps and no 4-KiB payloads.
All 14 prior conditions and their negative/outlier observations remain in
`MEASUREMENT_REPORT.md` and `../results/campaign`.

## Boundaries and stopping decision

The Inline variant is callback scoped, blocks writers behind paused readers,
requires fixed exclusive participant registration, stores per-participant
indicators for every shard, and scans O(P) indicators at writer admission. It
has no fairness bound and is not a drop-in production Store interface. It does
not need complete snapshots, long-lived borrows, a global Root CAS, immutable
map reconstruction or a historical collector. Native contract tests and the
separate source review address correctness; timing alone cannot establish it.

The guest exposes nine CPUs, reports Xeon Platinum 8573C and successfully pins
workers. Physical isolation, NUMA placement and host co-tenancy are unverified;
PMU cycles remain unavailable. There are three repeats on one host. Backend
positions are fully rotated for the three variants, but these six conditions
were selected after the earlier experiment. This is a targeted followup, not
an exhaustive workload search or a confidence-interval study.

The defensible stopping decision is to retain Baseline as the general-purpose
default while preserving Inline scoped as a concrete option for workloads with
many concurrent reads and an explicitly acceptable participant/liveness
contract. Mixed reader progress and hot-writer CPU cost block a universal
replacement claim. No main-branch merge, additional variant or selective rerun
is justified by these results alone.
