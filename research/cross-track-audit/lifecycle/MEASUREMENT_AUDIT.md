# Independent measurement and cost-accounting audit

This audit reads frozen raw aggregates and, where retained, raw latency samples. It does not rerun any timing experiment, import the original summarizers, replay old binaries, infer missing cost as zero, or establish physical exclusivity.

Run:

```sh
python research/cross-track-audit/lifecycle/audit_numbers.py \
  --frozen /absolute/path/to/frozen \
  --repo /absolute/path/to/nazo-state \
  --out /tmp/lifecycle-numerical-audit.json
```

The complete independently recomputed comparison cells, source hashes, input hashes and limitations are retained in `numerical-audit.json`.

## Coverage and evidence limits

| Track | Independently processed data | Checks and limitations |
|---|---:|---|
| #2 concurrency | 336 runs, two matrices | Throughput denominator, worker-count bounds, quantile ordering, repetitions and matrix-2 stronger-control ratios. Raw latency samples are absent upstream, so their reported quantiles cannot be independently reconstructed. |
| #4 expiry evidence | 3,036 timed rows plus both deterministic-work files | Every `active+drain` identity, all repetitions, matched trace/output/drain digests, and every active, active+drain, setup+active+drain median. |
| #5 space-time | 1,150 runs across five retained batches | Matched visible results and operation counts, normalized timings, stale-minimum exact scan counts, all cohort phases and five-batch medians. |
| #17 math physics | 651 runs = 579 diagnostic + 72 smoke | Raw JSON-to-CSV fields, **663,564** retained foreground samples, every nearest-rank quantile/max, phase sums and all comparison medians. |

Thirty measurement-source hashes were checked against the exact Git objects named in the recorded manifests. No numerical discrepancy was found in the published headline comparisons under their stated definitions.

## 1. #2: the read result and write counterexample both survive

At eight workers in matrix 2, packed/split throughput relative to the better of the two one-lock-per-pair median controls is approximately:

| Workload | Packed | Split |
|---|---:|---:|
| Hot pure reads | 68.23 | 58.31 |
| Hot 95%-read | 2.03 | 1.275 |
| Hot pure writes | 0.228 | 0.210 |
| Disjoint pure writes | 0.508 | 0.358 |

The ratio is a restricted fixed-scalar workload comparison. Pair locks legitimately exploit the measured fixed two-cell footprints. It is not evidence that arbitrary overlapping transactions have one such static lock, nor evidence that every versioned protocol loses on writes. On the other side, owned scalar snapshots do not include arbitrary borrowed-value lifetime or owned extraction. The finite generation-refusal contract is real and must remain visible.

CPU and RSS are whole-process measurements including setup/warmup/validation/sorting; those fields do not isolate the algorithm's timed interval or storage footprint. Latency quantiles are only retained aggregates here. This audit cannot reconstruct unretained samples and does not pretend to.

## 2. #4: including recorded setup changes one early cell

The published definitions are accurate: `lifecycle_ns` is active work plus final drain. Under this definition the first matrix gives one strict coverage median win out of 33 workload/size cells, and the strengthened matrix gives zero out of three. The new audit additionally computes **each run's setup+active+drain before taking the median**, rather than adding phase medians.

The first matrix then has **two**, rather than one, strict median wins. The extra cell is sparse occupancy with 65,536 slots:

| Cost definition | Coverage | Best other measured control (eager heap) |
|---|---:|---:|
| Active | 633,050 ns | 493,813 ns |
| Active + drain | 705,715 ns | 567,211 ns |
| Setup + active + drain | 836,773 ns | 1,024,796 ns |

This is **not a correction to an erroneous original number**: the original report explicitly defines its cost window. It is a useful scope correction to any cross-track statement that the candidate lost that cell under *every complete-cost accounting*. Short-lived indexes can make initialization part of the relevant objective.

The stronger confirmation still has **zero out of three wins under all three definitions**. Its occupancy-tree ablation resolves the originally favorable sparse-occupancy case at 1,048,576 slots. That does not constitute a confirmation at the smaller 65,536 setup-dominated shape, so the early smaller cell remains a descriptive unconfirmed observation; it is not an established advantage or a reason to repeat a broad matrix.

The structural complete-coverage lemma remains correct despite these performance results. Its failure to pay in a specific implementation does not prove that all representations of the same mathematical evidence are unprofitable.

## 3. #5: work counts are stronger than selected small timing differences

All matched component inputs agree on checksum, removed/resident counts and timed operation count. In every cell-based `renew_min_sweep` row, actual resident examinations equal `cycles*n`, while removals are zero. This directly demonstrates stale-minimum repair debt for that representation. It is not an expiry-algorithm-family lower bound.

The strongest comparator correction remains valid: one global conservative bound gives the same one-probe no-due shortcut as a tree. Tree advantage for one selected due leaf is a discovery advantage, not elimination of the filtering work inside that leaf. The actual leaves are unbounded hash maps; bounded-leaf formulas cannot silently describe their worst-case capacity work.

True fixed shared leases eliminate per-member assignments by factorization. Singleton storage defeats the apparent universal benefit of a materialized singleton comparator. Invalidated members remain resident and their eventual destruction is not part of those short invalidation timings. Several component setups were intentionally excluded and have no per-case timer retained; an end-to-end object lifetime cannot be recovered by arithmetic from absent data.

## 4. #17: charge setup/reset separately without relabelling the original cycle

The original `lifecycle_ns` is foreground+maintenance. In foreground bursts this includes notification drainage and a common terminal expiry. Maintenance experiments separately exclude reset work and initial population, as stated in the source and manifest. The audit additionally reports `population_ns+excluded_reset_ns+lifecycle_ns` for every run.

For 65,536-slot dense maintenance, the strengthened per-cycle medians are:

| Control | Original cycle, ms | Population + reset + cycle, ms per completed cycle |
|---|---:|---:|
| Scan | 2.327664 | 4.829970 |
| Flat | 4.424071 | 7.477256 |
| Tree | 20.531090 | 40.979311 |
| Eager heap | 9.296622 | 12.355827 |
| Adaptive eager heap | 4.155614 | 6.728647 |
| Deferred inbox | 5.937048 | 11.448418 |
| Adaptive inbox | 4.500530 | 9.564817 |

These extra sums are recorded-section costs, not measured complete wall-clock lifetimes: the constructor, wrapper gaps, validation/output and final destruction have other or absent timing scopes. For concurrent foreground work, the foreground interval spans the first worker start to the last worker finish; it is not a sum of worker CPU times. All source/CSV arithmetic is consistent with those definitions.

## 5. What this changes scientifically

The experiments reliably falsify broad claims about the *tested implementations and stated windows*. They do not prove a mathematical direction impossible. They also do not provide sufficient complete-engine evidence to certify an algorithmic breakthrough. The useful stage-specific evidence is the proven invariants, explicitly retained adverse traces, and measurements that identify which cost was moved elsewhere.

None of the four tracks establishes exclusive physical hardware resources or all required native-value/transaction/durability semantics for its candidate. This is a limitation on the strength of performance claims, not an admission rule for continuing foundational research.

## Checker development failure record

The first numerical-checker run treated missing foreground percentiles in maintenance-only rows as numeric text and failed while parsing an empty string. Those rows legitimately have zero foreground samples. The checker was corrected to compare the empty sample case with a zero internal sentinel; the second run completed all checks. No data row was removed or altered, and no measurement discrepancy was hidden by this parser correction.
