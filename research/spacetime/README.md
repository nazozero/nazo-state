# Can state storage share a space–time model?

This is an exploratory research track for nazo-state, tracked in [issue #5](https://github.com/nazozero/nazo-state/issues/5).
The baseline is `306d40af3cbf2fa591ddc7735064078ce2000903`.

## Stage 1 outcome and evidence

[Read the full stage report](REPORT.md). The local falsification and measurement
stage is complete, with 1,150 measured trials and independent review. It found
conditional sharing opportunities and explicit counterexamples, not evidence of
an original general storage breakthrough. Production source and main are unchanged.

Final evidence uses `results/strengthened/` (expiry source `36367bb`) and
`results/minimal-cohorts/` (lifetime source `7ae9493`). Earlier rounds remain
labeled diagnostic evidence. Read `STATUS.md` to resume the broader research.

## Question

Can arbitrary-key location, exact TTL, frequent renewal, sparse expiration,
bulk invalidation, safe memory reclamation, transaction visibility and durable
publication share representations that remove measurable work without weakening
their guarantees? A negative result is admissible. A familiar index, timer,
epoch, generation counter or MVCC representation must not be presented as new.

## Semantic contract

- A finite deadline is exclusive: a new read at time `t` sees a record iff
  `t < deadline`. An absent deadline is infinite. Active cleanup is separate
  from this exact observation rule.
- A returned borrow remains safe through its entire declared scope, including
  when time advances beyond the deadline. Expiration alone cannot free it.
- Renewal, replacement and deletion must apply to the correct incarnation.
  Delete/reinsert must not let stale cleanup metadata remove a replacement.
- Multi-key changes need an explicit atomic visibility rule. A physical clock
  value alone does not establish that rule or a memory-order happens-before edge.
- Durable acknowledgement requires the same actual persistence barrier as its
  comparator. A logical timestamp cannot substitute for that barrier.
- Bulk logical invalidation and physical destruction are measured separately.
  Destroying `k` independently owned objects has at least `k` drop actions unless
  their representation explicitly changes this requirement.

## Stage 1 gates

1. Fixed baseline and independent first-round candidates are saved before coding.
2. Each candidate has assumptions, invariants, cost claims and rejection cases.
3. Related work uses primary publications or pinned source; originality remains
   unproven unless a concrete difference survives that comparison.
4. Executable counterexamples and model tests precede performance conclusions.
5. Hardware measurements preserve all small aggregates and reproduction commands.
6. Independent review checks semantics, code and interpretation.
7. The final stage record states supported findings and unresolved claims. A
   partial implementation, elapsed time or context limit is not a result.

## Fair comparison

Reduced prototypes may test the cost of an index or lifetime representation, but
must name omitted features. A sequential, volatile prototype is not evidence of
an improvement to concurrent serializable durable nazo-state. Identical key
hashing, clock sampling, value representation, renewal API, cleanup semantics,
workload and initial state are required for a component-level comparison.
API improvements are reported separately from index improvements.

Research uses Rust 1.100.0. Large raw datasets are not retained: deterministic
input generators, seeds, source SHAs, machine information, per-trial aggregates
and exact commands are sufficient to reproduce every reported experiment.
