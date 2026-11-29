# Bounded recourse and symbolic frontier plan

Fixed parent: `e4743a0748e783bebbd7746edddb78c878ee7ef4`; Issue #29.

## Frozen hypotheses before computation

1. **Explicit two-stream lower bound.** For every integer `r>=1`, an adaptive
   up-growing width-two adversary on `3r+3` events defeats any strategy that
   changes at most `r` existing event-to-stream assignments on each arrival.
   Construction: a chain of `r` events incomparable with one singleton;
   `2r+1` universal-above events; then choose which old side is incomparable
   with the last event. The zero-recourse case uses the parent's four events.
2. **Frozen component prefix.** Only the latest nontrivial incomparability
   component and the following singleton chain can change on an arrival.
   All earlier nontrivial components are permanently sealed in this model.
3. **Symbolic alternative.** Two immutable chain-expression roots for the
   active component, plus an interval representing the singleton tail,
   admit `O(1)` fresh expression nodes per insertion after dependency-side
   and tail-cut discovery. This does not give constant explicit event
   recourse, constant query cost, or constant retained history.
4. **Sharp finite horizon, derived before the next run.** A threshold strategy
   attains budget `r>=1` through `3r+2` arrivals: if the active component has
   size at most `r`, make the tail monochromatic and flip the component when
   needed; otherwise alternate the tail and recolour at most half of it.
   A join clears the tail, so changing modes has no retrofit cost. This is a
   complete online strategy; future input is not consulted.
5. **At most one event recolouring, before the next run.** The symbolic
   construction never flips an old rigid component. Singleton tail events
   start in slot zero; the only old-event change is moving such a tail to
   slot one while it enters a rigid component. Thus each event changes at
   most once and cumulative explicit recourse is at most `max(0,n-3)`, sharp
   for this construction. Add a separately simulated per-event ledger.
6. **Stable-cut acceptance, before execution.** Enumerate every reachable ideal
   through seven events, test Prefix/FrozenCuts classification and every old
   birth certificate after extension, then every ideal-pair union/intersection
   through six events. Use explicit masks as the oracle, separate from the
   new Rust program. Budget 60 seconds; no performance inference.
7. **Implicit recovery heads, before execution.** A focused oracle will check
   only the newly derived at-most-two predecessor-head reconstruction and
   complete-prefix generator replay through seven events. Birth colours come
   from the independent incomparability-graph simulation, not the pair-clock
   transition code. Compare the recovered heads' closures against explicit
   predecessor masks. Budget 60 seconds; no physical-crash or sparse-recovery
   inference and no repeated full membership/ideal-composition matrix.

## Acceptance and budget

Write complete mathematical proofs separately from finite evidence. Enumerate
all naturally labelled width-two posets through at most eight events; validate
every insertion's component restriction and the symbolic operation against
explicit sets. Independently enumerate final two-colourings for the adversary
at small `r`. Per command budget: 60 seconds initially. Save compact counts,
counterexamples, and command/source identities; no large state dumps or timings
as performance evidence. Root owns commit/push and Issue updates.

## Recovery

Read `RESULTS.md` and run `python3 verify_frontier.py` from this directory.
The checker is finite mathematical verification, not a concurrent Rust model,
proof-kernel formalization, or benchmark. No other live research workspace or
branch is an input.
