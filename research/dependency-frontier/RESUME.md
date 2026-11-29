# Issue #29 recovery entry

Select the exact latest SHA in [Issue #29](https://github.com/nazozero/nazo-state/issues/29).
Branch: `research/dependency-frontier-20261129`.
Fixed parent: `e4743a0748e783bebbd7746edddb78c878ee7ef4`.
Write only `research/dependency-frontier/`; do not read/modify concurrent live
tracks, merge main, or substitute a moving parent. New Rust is exact 1.100.0,
Edition 2024. The production manifest is not this standalone research build.

## Current accepted state

Read [REPORT.zh_CN.md](REPORT.zh_CN.md), [README.md](README.md), and
[VERIFY.md](VERIFY.md) for complete result and reproduction scope.

- Sharp explicit two-chain event-recourse budget: zero for N<=3; floor(N/3)
  for N>=4. Matching online strategy and adaptive adversary are proved.
- Fixed-orientation policy changes any event at most once. Its total bound is
  max(0,N-3), with a tight family for that policy.
- Final `pair_clock.rs`: one immutable two-word principal stamp per event,
  two additional frontier-control words, no color index or tail scan.
  Complete parent-list insertion costs O(d+1) logical word operations;
  historical membership and generated max/min operations are constant cost.
- Independent Rust checks pass all 17,344 traces per dense/run/pair backend
  through n=8. Complete generated-algebra checking separately includes
  16,016,062 join/meet cases. Three standalone Rust sources pass 9 targeted tests.
- Long-tail and alternating structural counts are saved at 1,024 and 65,536
  events. They are not timing/performance-isolation measurements.
- Complete accepted-prefix control replay and at-most-two closure-equivalent
  recovery heads are proved. Sparse ideal continuation remains unresolved.
- First missing recovery event reduces the width of the retained later suffix
  by at least one. At width two it is a chain, not necessarily an ordinal suffix.

## Essential constraints that must survive continuation

Generated certificates only: zero, accepted principal stamps, max/min thereof.
Arbitrary raw numeric pairs can invent dependencies and pass a false width test.
Different generated pairs can denote the same ideal; generic semantic
equality/subset is not numeric equality/order. Event principal membership is
exact. Complete true parent edges are inputs, not a solved conflict-discovery
protocol. Old comparisons do not change, arrivals are up-growing, width<=2,
identities are not reused, and event levels fit a machine word.

Adaptive two-chain covering and its online-dimension connection are prior art.
Worldwide originality or speed/memory dominance over the strongest known
controls has not been established. Native effects, borrowing, FnOnce, exact TTL,
multiwriter publication, allocation-panic staging, physical sync and safe
reclamation are later gates. Do not infer them from scalar stamp tests.

## Next executable research task

Develop and prove continuation from a **non-prefix recoverable ideal** while
preserving original surviving IDs and every retained old certificate meaning.
Start with `certificates/SPARSE_RECOVERY.md` and `math/PAIR_CLOCK_REVIEW.md`.

1. Freeze a recovery model: true stable effects/evidence, retained stamp set,
   accepted-ID high-water mark, and explicitly charged optional control records.
2. Reproduce the two-event missing-control ambiguity, b-only recovery, and
   the four-event a<h / b<d example where old control rejects a legal continuation.
3. Use first-hole width reduction to propose an exact restart state. The complete
   retained prefix is not automatically below the retained suffix. Prove its
   decoder and all valid future width-two extensions, or provide a smallest
   counterexample/information obstruction.
4. Exercise arbitrary interleaved-chain holes, held old certificates and each
   staging/sync/publication/reclamation crash cut before a physical-file prototype.

Save the new hypothesis, source, command, budget and partial evidence before
expensive work. Commit/push each accepted or refuted step and update #29 with
the exact SHA. Do not rerun old timing matrices or broaden finite tests without
a specific unresolved risk. The journal records prior recovery checkpoints.
