# Independent inline-followup measurement review

**Verdict: the retained measurements and report pass the independent source,
endpoint and arithmetic checks. They establish useful local wins, but do not
support replacing the ordinary Baseline generally.** Mixed reader progress,
hot-writer CPU cost and the regression against node-based Scoped in hot paired
transactions must remain part of the result.

This reviewer is separate from the inline implementation and benchmark/report
authors. Source/contract admission is in `INLINE_REVIEW.md`. No performance
process was launched by this reviewer. The independent arithmetic program is
`independent_inline_audit.py`, derived only from this reviewer's earlier
independent audit; neither author audit implementation was read or called.

## 1. Frozen identity and audit result

| Item | Identity/result |
| --- | --- |
| Measured source | `64a6e84822312dd063ddc85bf4a1267eb6d156f1` |
| Measured binary SHA-256 | `d9fdc5d7e46efe30789135849bfeac8056955e60f23af876bda839bcd990dd71` |
| Raw SHA-256 | `bc88be668ec8e79a42716d8f5abe3c3ce22c267a2fc0a46c0b950721d27d1833` |
| Summary SHA-256 | `5c14c3b4819c50a4b14b3efa53cb5f7a8b1289d2390f5f911ba21adc87589462` |
| Independent aggregate digest | `5e86859e692719324b36be347ab2967c16f2e2905fc4ae1582c3ad0f920a3066` |
| Complete run | 108 processes / 324 role rows / 108 three-repeat summary groups |
| Source integrity | All 29 manifest files match the recorded Git commit and current measured files |
| Production control | Sources and root Cargo files remain identical to Baseline `306d40af3cbf2fa591ddc7735064078ce2000903` |
| Rate equations | All 648 role/lifecycle equations match |
| Warmup/final-version equations | All 108 match |
| Summary cells | All 8,532 numeric, empty and repeat-count cells match |
| Campaign time | 48.44944447599846 seconds; no missing process |

The audit verifies seeded order, every command, exact stdout hashes, all three
roles, affinity/admission flags, operation blocks, sample rules, lifecycle
decomposition, source/ELF identity and every summary minimum/median/maximum.
Its output is `inline_measurement_audit.json`. As in the original experiment,
compact raw stdout does not retain individual latency samples. The review
reconstructs cross-run aggregates, not within-process percentiles.

All comparisons below use the three backends remeasured in this one binary.
The old R3 values are not denominators for this followup. Source changes
include representation, implementation details and compiled layout, so the
measured difference cannot be apportioned precisely to one removed allocation.

## 2. Complete six-condition result

These are the independently reconstructed median **reader / writer million
operations per second** from unsampled throughput runs. An absent role is a
dash. Each paired operation is one two-key transaction. Separate role medians
can come from different repeats; exact joint points remain in the raw records.

| Condition | Baseline R / W | Scoped + Node R / W | Inline scoped R / W |
| --- | ---: | ---: | ---: |
| Seven readers, one hot key | 8.587 / — | 324.769 / — | 358.433 / — |
| Three readers, 1,024-key sweep | 45.357 / — | 120.300 / — | 145.605 / — |
| Four disjoint writers | — / 82.234 | — / 60.514 | — / 90.691 |
| Three readers + four disjoint writers | 9.540 / 35.095 | 2.535 / 29.750 | 2.675 / 42.323 |
| Four hot writers | — / 6.736 | — / 4.540 | — / 7.199 |
| Hot paired transactions | 0.034 / 0.036 | 2.417 / 0.215 | 1.801 / 0.186 |

The observed ranges support several distinct decisions:

* Hot pure reads: Inline is 356.473–363.335 M/s; Scoped + Node is
  324.478–329.984; Baseline is 8.210–9.195. The ranges are separated in these
  three repetitions. Inline's median is about 41.74 times this run set's
  Baseline median, with comparable total process CPU usage. This is a narrow
  no-writer condition, not a mixed-workload fairness result.
* Sweeping pure reads: Inline is 144.532–146.732 M/s, above Scoped + Node's
  116.249–123.291 and Baseline's 41.415–47.142 in all observed repetitions.
* Disjoint writes: Inline is 89.768–93.110 M/s versus Baseline's
  81.539–83.055, again with separated ranges and comparable CPU usage. The
  approximately 10.3% median advantage is a useful complete native-path result
  for this 64-byte, present-key overwrite workload.
* Ordinary mixed load: Inline reader throughput is 2.666–2.693 M/s, entirely
  below Baseline's 8.514–9.743. Inline writer throughput is 41.805–42.991 M/s,
  entirely above Baseline's 34.885–36.536. This is a clear tradeoff, not a
  Pareto improvement: the approximately 20.6% writer-median gain accompanies
  an approximately 72.0% reader-median loss.
* Hot writes: Inline is 6.862–7.365 M/s versus Baseline's 6.452–6.903, so the
  ranges overlap. The median elapsed-throughput gain is only about 6.9%, while
  CPU cost becomes worse as shown below. It is not a lower-cost hot-path win.
* Hot paired transactions: both Inline roles are above Baseline in every
  observed throughput range. However, Inline readers at 1.459–1.893 M/s are
  entirely below the older Scoped control at 2.393–2.921. Inline's writer
  median is also lower than Scoped's, with overlapping writer ranges. Removing
  the Node does not make every contended path faster.

Pair readers use exclusive transaction gates, not projected point reads.
Neither the paired win over Baseline nor the difference between the two
scoped representations can be credited to exact native projection. Different
attained read/write mixes and scheduling are visible, but the data do not
identify a single cause for every difference.

## 3. CPU endpoints change the conclusion

The following median **process CPU nanoseconds per completed operation** is
computed separately for each single-role process, then summarized. It is not
the ratio of separately summarized CPU and operation medians. Process CPU
includes setup/warmup/output/teardown, and is not a hardware cycle counter.

| Single-role condition | Baseline | Scoped + Node | Inline scoped |
| --- | ---: | ---: | ---: |
| Seven hot readers | 811.445 | 21.582 | 19.643 |
| Three sweeping readers | 66.523 | 24.998 | 20.718 |
| Four disjoint writers | 48.917 | 66.315 | 44.369 |
| Four hot writers | 444.953 | 885.922 | 558.285 |

In the hot-writer condition Inline uses 1.608 process CPU seconds versus
Baseline's 1.197 over comparable operation windows. Its median CPU cost per
write is about 25.5% higher. The modest throughput improvement therefore does
not establish lower compute cost. In disjoint writes, both process CPU times
are about 1.609 seconds and Inline's per-write CPU cost is lower.

The mixed case uses about 2.812 CPU seconds in Inline versus Baseline's 2.518.
For reference, the per-run sum of completed reads and writes divided by process
CPU, then summarized, is 6.408 versus 7.091 million operations per CPU second.
That sum combines different attained read/write mixes and is not a normalized
replacement score; it does show why the writer rate alone is insufficient.

In hot paired transactions Inline uses about 2.791 CPU seconds versus
Baseline's 0.513. Its per-run aggregate transaction/CPU-second median is
0.287 million versus 0.056 for Baseline, but below Scoped + Node's 0.396.
Again the achieved mixes differ, so the elapsed throughput ratio is neither
the CPU efficiency ratio nor a universal cost comparison.

## 4. Tails, pauses and completion

Latency measurements use separate processes, timing every writer operation
and approximately one in sixteen reader operations. Their achieved loads are
different from the unsampled throughput table. Within-process worker pooling
does not expose an individual worker's starvation or establish fair admission.

The three Baseline hot-pair reader runs retain only 932, 846 and 895 samples.
They are the only reader runs below 1,000 samples in this followup. Their
P99.9 values are sparse order statistics, not stable population-tail estimates.
All nonempty writer runs have at least 15,312 samples. Individual samples are
not archived; the independent audit checks their reduced counts, order and
endpoints without claiming to reconstruct those percentiles.

Inline's ordinary mixed reader median P95/P99/P99.9 values are
1,909/7,836/30,252 ns, versus Baseline's 769/2,132/18,164 ns under the respective
latency-pass loads. The lower Inline writer P99.9 in that condition does not
erase the reader regression. In hot paired writes, Inline's P99.9 median is
301,635 ns versus Scoped + Node's 159,246 ns; another retained negative result.

The largest observed service interval is 14.174 ms for an Inline mixed reader;
the largest writer interval is 14.169 ms in the same process. No single cause
is assigned without diagnostic evidence. Maximum startup lag is 1.851 ms, and
the longest role interval reaches 418.013 ms. The rate equations use these
actual common-epoch durations rather than an assumed 400 ms.

All overwrites already destroy the old native payload synchronously. The
lifecycle interval extends from the common epoch through joining, all-key
version validation and Store destruction. Initialization/warmup and final
quantile sorting are outside that interval but inside process CPU/wall time.
Maximum final Drop is 0.473 ms and maximum final validation is 0.798 ms across
this run set; writer lifecycle rates include them. This smaller experiment
cannot refute the older large-map Drop outlier because it has only 1,024-key,
64-byte conditions.

## 5. Report verification and stopping boundary

The finalized `sources/INLINE_MEASUREMENT_REPORT.md` has SHA-256
`3886570841adbbd17c7977f12c3e056082a45b4db1d05386c51a3c965ae2bd69`.
Independently parsing exact raw stdout verified all 18 throughput/CPU rows,
four CPU-per-operation rows, 24 latency/sample rows and twelve lifecycle rows:
**294 displayed numbers and twelve absent-role markers**, all matching their
documented rounding. The maximum Drop/validation/start/finish values and the
301,190-byte complete data bundle statement also match. The opening was
clarified to avoid crediting this followup with removal of a history queue
that the prior Scoped implementation never had.

The fresh receipt observes affinity CPUs 0–8 and an unavailable PMU cycle event
with errno 2. Physical exclusivity and NUMA placement remain unverified. Three
repetitions and these six post-R3 targeted conditions do not establish general
confidence intervals, hardware-independent scaling or service SLOs. R4's less
extreme scheduling observations cannot be assigned to an algorithm improvement
by comparing them with R3's different run set.

The correct stopping decision is to preserve the inline Scoped prototype and
its concrete pure-read/disjoint-write opportunities, retain the production
Baseline as the general default, and keep the mixed-reader and hot-write CPU
counterexamples. The fixed-participant interface, O(participants) writer
admission scan, callback-wide blocking and lack of fairness guarantees remain
material limits. This review authorizes no main merge and requests no further
experiment or additional variant.
