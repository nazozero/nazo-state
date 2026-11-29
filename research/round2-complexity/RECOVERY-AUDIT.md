# Continuation recovery and accounting audit

Date: 2026-11-29 (Asia/Shanghai). Base: `1b5bcdfc0eb781f31b51ea8292c8fd1b339af120` on the requested research branch. Remote `git ls-remote` and the connected Issue #19 agree. The matrix source remains C5 `3f6ebc0462f7226d4aa4c60ae2fca5e7c7d98e3b`.

## Evidence preserved

All original result, sample, build, environment and solver records remain immutable. This continuation does not repeat the 228-case timing run or the uncertified Z3 solve. Reported exact Rust 1.100.0 execution belongs to the original build record; this new environment has no Rust executable on PATH. Python-only arithmetic verification does not replace a Rust compiler or constitute a new hardware measurement.

## Two source-level corrections

1. In `prototype/src/bin/screen.rs`, the primary interval ends after `store.drain()`. Subsequent final-state checks, sample sorting/formatting/output, and automatic destruction of store/support objects are outside it. The trace's outstanding hint maintenance is charged by drain, but object destruction and allocator release have no isolated timer. Never call `constructor + support + active + drain` a complete destruction-inclusive lifecycle. Whole-child wall/CPU observations include teardown together with process/harness/warmup/validation/output costs and cannot identify its isolated duration.
2. `GroupParity::johnson_6_3(&shape, v)` and `GroupParity::new` consume the Shape slots and distance parameter during construction. The driver reports runtime retained Shape capacity as zero for this variant, correctly for the object itself, but this does not erase the executed Shape preparation. Charge the actual recorded Shape preparation when describing this executable's construction. Do not invent an optimized constructor that was never measured. Pair/direct/Nazo do not require the Shape support structure as a data-structure mechanism, but the harness nevertheless builds it; report that executed subtotal separately.

The independent validator will retain hot operations plus final drain, constructor, executed support preparation, whole-child observations and unknown isolated destruction as distinct fields. It will independently recompute counts of hint contributions, pending entries, queries and updates. Capacity-based byte counts exclude allocator metadata and are not measured RSS/PSS or a reconstructed allocation event trace.

## Interpretation at the correct scientific stage

These corrections limit timing claims; they do not discard the finite RIR identity or the research direction. A large fanout is exact for the explicit matrix representation, not a lower bound for all representations. A stale-hint counterexample motivates coherent-state models and derivative accounting. The graph-incidence interpretation is a mathematical research question independently of engine viability. Later integration still has the original equivalence and exclusive-hardware obligations.

## Recovery instructions before new work

Publish this checkpoint, update Issue #19, then freeze and publish the independent numerical checker before executing it. Keep the original evidence untouched. Publish any new finite obstruction/certificate checker before running it. Save proofs, failed subclaims, source identities and next questions incrementally; keep Issue #19 open and main unchanged.
