# Local publication and scoped native ownership — Issue #33, round six

Independent continuation from `94f52885509d9a7ae08798ee3c8f7d790ca2bac7`.
Branch: `research/33-local-frontier-round6`. Rust 1.100.0, Edition 2024.
All parent evidence and production code remain unchanged. No main merge.

## Governing priority correction

The user explicitly corrected the objective during this round: minimize necessary
computation and achieve the best actual performance. Originality is optional,
not an acceptance criterion. Keep a well optimized existing method when it wins;
do not preserve a prior construction, snapshot capability, or unifying theory
at the expense of the shortest correct ordinary path. The actual Baseline and
simple competent controls govern selection. Descriptor research is restricted
to already useful proofs/counterexamples unless a concrete need justifies more.

## Completed result and recovery

**Keep the actual Baseline as the general default.** The minimal Inline scoped
candidate has measured read-only and disjoint-write benefits, but mixed readers
still regress and hot-writer CPU cost rises. Originality is not a selection
criterion. The complete decision is in [the Chinese report](REPORT.zh_CN.md).

Both campaigns are complete: 336 original processes plus 108 targeted inline
processes. All runs, negative cases, CPU costs and sample limits are retained;
no benchmark remains running. Only this research directory changes. No main
merge has occurred.

| Evidence | Entry |
|---|---|
| Recovery / next smallest question | [RESUME](RESUME.md) |
| Required ordinary semantics | [Independent contract audit](review/CONTRACT_AND_COMPATIBILITY.md) |
| Necessary obligations versus chosen costs | [Cost map](theory/COST_BOUNDARIES.md) |
| All 14 original conditions | [Report](sources/MEASUREMENT_REPORT.md), [data](results/campaign/receipt.json), [independent review](review/MEASUREMENT_REVIEW.md) |
| All 6 minimal inline conditions | [Report](sources/INLINE_MEASUREMENT_REPORT.md), [data](inline-harness/results/campaign/receipt.json), [independent review](review/INLINE_MEASUREMENT_REVIEW.md) |
| Minimal inline native implementation | [Source](inline-prototype/src/lib.rs), [validation](inline-prototype/VERIFICATION.json), [source review](review/INLINE_REVIEW.md) |
| Exact projection / ownership result | [Conditional proof](theory/PROJECTED_PERMISSIONS.md), [source review](review/CODE_REVIEW.md) |
| Delayed installer counterexamples | [Conditional closure](theory/INSTALLATION_CLOSURE.md) |
| Final report and artifact checks | [Independent report review](review/FINAL_REPORT_REVIEW.md), [integrity receipt](results/final-audit.json) |

## Campaign provenance

The first full native campaign is complete: source
`e6365ab504eba8e254b7bf10d09a447700c22b2b`, data checkpoint
`987f4b4e1b7fcd80739bcd702642e61c311b71d0`. All 336 processes and their losing
cases are retained in [the campaign](results/campaign/receipt.json).
[The complete report](sources/MEASUREMENT_REPORT.md) and
[independent numerical review](review/MEASUREMENT_REVIEW.md) distinguish
read-hotspot gains from ordinary mixed/write regressions. Projection is not
required for the strongest pure-read result; the simpler scoped mode wins
that comparison. No production replacement follows from it.

One targeted followup now removes the same-layout controls' remaining per-value
Node allocation: [inline-prototype](inline-prototype/README.md) keeps the actual
Baseline inline table and ordinary lifetime semantics, changing only admission
to distributed scoped reader slots and local TTAS writer gates. This is a known
blocking technique, not a novelty requirement. Native contract validation and
[independent source review](review/INLINE_REVIEW.md) are complete. The separate
[inline harness](inline-harness/README.md) completed its source-frozen,
108-process comparison with actual Baseline and the earlier scoped layout in
one executable. Its source is `64a6e84822312dd063ddc85bf4a1267eb6d156f1` and data
checkpoint is `98466791c8bf957151604f7786b564a4ac48e89e`. Read the complete
Inline report before drawing a workload-specific conclusion; do not use an
old campaign's Baseline as the new experiment's denominator.

The early native prototype is preserved at
`59ad097fcabea3370b0388837f209240be795371`. Its 24-process, 30 ms development
smoke is an execution/measurement check, not a performance result: one repeat,
low tail sample counts and separate worker start times forbid a winner claim.
It exposed costs that motivate the final experiment, not a requirement to keep
the candidate. Final measurements use a common coordinator start instant.

## R0 research questions (no result claimed here)

1. Baseline ordinary reads are callback-scoped; update/transaction callbacks run
   exactly once under isolated dependencies, and insert/remove return an owned
   old value synchronously. Full snapshots, persistent old-version guards and
   expected-whole-View CAS belong to the C4 research API, not Baseline.
2. Can a same-slot permission transition from directory lookup to one native
   object permit in-place local publication, while the replacing operation
   itself carries the exact death obligation until synchronous completion?
   This would have no global Root, no per-update full metadata copy and no
   history inventory. A paused directory lookup can still block its shard;
   a paused projected borrow must still delay the particular owning return.
3. In a separately stronger helpable protocol, can consuming every expected
   installation identity close future descriptor installation? Existing
   exposure count zero alone is insufficient. Keep this model separate from
   the ordinary implementation; it is not evidence of an implemented MCAS.

Distributed reader announcements, hazard protection, strict two-phase locking
and multiword CAS are known techniques. The candidate's exact scope and proof
obligations, not renamed components, define the research contribution. No
world-priority claim is made. Same-layout locked/scoped controls and the actual
Baseline must be measured, including adverse paths and native destruction.

Navigation: [recovery](RESUME.md), [experiment contract](EXPERIMENTS.md),
[contract audit](review/CONTRACT_AND_COMPATIBILITY.md).
