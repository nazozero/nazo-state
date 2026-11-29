# Second construction: frozen cuts, direct dependency queries

Frozen hypothesis before the new Rust experiment (2026-11-29).
The first immutable-expression implementation is retained as an accepted
reference; do not overwrite it or its receipt.

## Stronger invariant

Fix the symbolic policy's rigid-component orientation forever. The arrived
IDs split into a permanently colored prefix F and an unbound singleton tail.
Every ideal that touches the tail is a natural ID prefix. Every other ideal
is two cuts over permanent colors. Hence use `Prefix(k)` or
`FrozenCuts(c0,c1)`; old certificates need no mutable stream map or tree root.

Store each event's *own principal ideal* certificate separately from the
index of natural-prefix color cuts. These differ already for two incomparable
events and must never be confused.

Normalize a Prefix whose endpoint has become permanent by reading its prefix
color index. A Prefix ending in the live tail contains every frozen ideal.
Union/intersection then use maxima/minima of the two permanent cuts or the
tail prefix endpoints. Received parent certificates union exactly defines a
new event's predecessor ideal; d supplied parents cost d such operations.

## Two storage controls

1. Dense immutable finalized rows: store final color and the previous latest
   opposite-color ID. Prefix cuts and membership use O(1) reads. Consuming a
   tail of t events writes t+1 rows; each event is finalized at most once, so
   total finalization work is O(n). Worst update remains linear.
2. Immutable finalized intervals: each row family has a uniform tail run and
   one opposite-color new event. Append at most two Run records, each holding
   bounds, color and the previous latest opposite-color ID. A binary search
   returns color and cumulative prefix cuts in O(log R) comparisons. Total
   dependency insertion is O((d+1) log(R+1)) plus constant record appends;
   allocator capacity growth is separate/amortized, not a worst-case write
   guarantee. Certificate size stays constant and old records never change.

The algorithm does not add order constraints or omit dependencies. Both
backends represent exactly the same event ideals; all semantic inputs,
old certificates and dependency edges are shared controls.

## Acceptance and limits

Compile a separate safe `frozen_cuts.rs` on Rust 1.100.0 / Edition 2024.
Independent Python explicit-set oracle must check all width-two natural
presentations through n=8, all old principal ideals, every old partition
snapshot, all unions/intersections, redundant parents and width-three
rejection. Compare row and run backends and the frozen first prototype.
Use long-tail and alternating rigid-frontier families to discriminate worst
row bursts from logarithmic run lookup, recording operation counts only.
Initial budget <=60 seconds per invocation; save source before large runs.

Later publication may expose only fully initialized and durable new records.
Old Prefix membership reads just IDs; old FrozenCuts reads only the earlier
permanent prefix. This observation is not yet a multiwriter or Rust memory
reclamation implementation. Scope remains immutable old dependencies,
up-growing width at most two, and explicitly supplied complete parent edges.
Prior adaptive chain covering already has deferred color sets; the claimed
research step is this exact stable-certificate normalization and full cost
construction, not invention of deferred coloring.
