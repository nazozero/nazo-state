# Independent pre-measurement review

This is an independent implementation review within this research track, not
external peer review or approval to merge. The reviewer authored the semantic
reference tests, not the index implementations or benchmark harness, and did
not inspect other parallel tracks.

## Reviewed obligations

- Retained leaf certificates remain <= actual deadlines and exact tournament
  minima survive lowering, threshold traversal and postorder repair.
- Coverage uses slot identities, every assignment contributes to the historical
  minimum, and resets are coherent under external serialization.
- Deleted/reused slots and padding cannot hide actual expirations.
- Indexed heap inverse positions survive swaps and dense rebuild; slots already
  removed before rebuild remain infinity and are not emitted twice.
- Benchmark checks exact collection sets and state in an independent pass;
  timed passes disable counters, consume output and perform mandatory final drain.
- Setup, active work, eventual drainage and metadata payloads have distinct
  documented accounting boundaries.

No critical correctness defect was found in these reviewed sequential models.
Ten semantic tests passed, including exhaustive tiny traces and seeded mixed
traces. This is bounded evidence plus a proof argument, not exhaustive proof
of arbitrary execution or concurrent engine semantics.

## Findings and resolutions before timing

1. **Order imbalance:** five or seven cyclic repetitions do not cover all nine
   algorithm positions. The planned matrix uses nine repetitions.
2. **Missing low occupancy:** the initial traces made every slot active. Add
   `sparse_occupancy` with one active timer per 64 slots; this exposes coverage
   completion on every extension and its possible O(log G) cost.
3. **Missing historical-minimum poisoning:** add `poisoned_epoch`, where an
   earlier transient assignment prevents a useful elevated bound even after
   full coverage.
4. **Missing permanently unreported member:** add `cold_anchor` to show that
   incomplete coverage may retain debt indefinitely despite hot renewals.
5. **Deferred-work accounting:** final drain is measured and exactly validated
   separately. Report both active and active-plus-drain results.
6. **Scope wording:** initial seven-control documentation now links the two
   added variants and their separate proof/cost model.
7. **Compiler lint:** Rust 1.100 Clippy reported one manual multiple-of check in
   the reference tests; use `is_multiple_of(4)` without changing test semantics.

## Deliberate remaining limits

- No independently implemented tickless wheel or integer trie is timed here.
- Only fixed slots and externally serialized operations are modeled.
- No hardware-counter attribution, ARM run, physical-core exclusivity guarantee,
  or full-engine/durability comparison is claimed.
- Very short per-call diagnostics contain clock overhead; batch total is the
  comparison metric, with exact logical work as a separate explanation.
