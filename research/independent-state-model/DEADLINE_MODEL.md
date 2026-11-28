# Deadline certificates: a deliberately non-novel control

## Why measure a rejected originality candidate?

Published precedents reject the basic invention claim. Measuring a minimal
control can still locate a real physical boundary: does shared repair of stale
information remove enough work to beat both sparse indexes and dense scans?
If it does not, do not integrate it merely for conceptual elegance. If it does,
that is evidence for a workload-specific engineering opportunity, not proof of
an original general state engine.

## Model and invariant

There are n fixed, externally serialized slots, actual deadlines d_i in an
ordered time domain extended by infinity, and certificates b_i <= d_i. Inactive
slots have d_i=infinity. Every internal node v of a balanced binary tournament
holds c_v=min{b_i : i is a descendant leaf}. Stable slot identity, not arbitrary
Key lookup or reclamation, is assumed in this component experiment.

An extension writes d_i only. An arbitrary earlier assignment still needs no
index write if d'_i >= b_i; otherwise set b_i=d'_i and lower ancestors until an
ancestor is already <=d'_i. Thus assignment costs O(1) on an extension and at
most O(log n) when crossing below the certificate. Delete is assignment to
infinity. Reusing a slot follows the same rule, so an old certificate may be
early but never late for the new deadline.

Cleanup at finite t prunes any c_v>t. At an admitted leaf it consults ACTUAL d_i:
emit/remove iff d_i<=t; otherwise refresh the early certificate to d_i. After
processing children, recompute their parent's minimum. Padding leaves are
infinity and are never admitted by finite t.

## Correctness proof

Initialization establishes b_i=d_i and exact internal minima. Extension/delete
preserves b_i<=d_i. An earlier assignment either preserves that inequality or
lowers b_i and every affected ancestor; stopping when the parent is already
smaller preserves its exact minimum. Cleanup only raises a leaf to its actual
deadline or infinity after removal, then repairs ancestors bottom up. Therefore
the invariants hold inductively under every operation.

If d_i<=t, then b_i<=d_i<=t and every ancestor minimum is <=t, so the traversal
cannot prune its path. The leaf is emitted. Conversely every emitted leaf is
checked against d_i<=t. Each leaf occurs once in the traversal. Hence cleanup
returns exactly the due set, with no obsolete-renewal deletion or duplicates.

Logical visibility at a time t remains the predicate d_i>t, independent of
cleanup. The prototype exposes actual deadlines; it does not implement the
baseline's real-time protected callback API.

## Work, space and the negative case

Let e be expired leaves and s admitted-but-unexpired certificates at one cleanup,
and k=e+s. The visited tree comprises their ancestor paths and at most one
pruned sibling per visited path node. At depth h there are at most min(2^h,k)
admitted ancestors. Summing yields O(1+k(1+log(n/k))), capped at O(n). The k=0
case is one root test. Each certificate repair requires an intervening assignment
that left it early; repeated extensions coalesce. Space is O(n), independent
of renewal count. No claim is made that this work bound is original.

Counterexample: set all n deadlines to a, extend all to z>a, then clean at
a<=t<z. Here e=0, s=n, and cleanup touches every record. It is incorrect to
describe the algorithm as output-sensitive in e alone. The restricted
record-only-update lower bound in `LIMITS.md` explains why this case matters.

## Falsifiable hypotheses

- H1: deferred extension reduces foreground metadata work relative to eager
  repair. Measure TOTAL cost including eventual repair; report frontend and
  maintenance separately.
- H2: shared-path repair beats a lazy heap at high repair density. Compare
  against a heap that switches to linear rebuild, not only repeated O(log n)
  pops. A sequential scan may be faster than both.
- H3: sparse cleanup saves enough record traffic to offset tree metadata and
  scattered reads. Compare small, cache-resident and larger populations, and
  clustered versus scattered due slots.
- H4: one representation wins across all these cases. This is deliberately
  strong and expected to be easy to falsify; do not report a selected win as H4.

## Planned controls and validation

The first lab checkpoint contained seven std-only Rust controls: one conservative scan, a
64-slot-block conservative scan, eager/lazy tournament, eager/lazy indexed
binary heap, and a lazy heap with dense rebuild after about n/log2(n) repairs.
All store one actual deadline per slot; no renewal event accumulation. The heap
has one fixed node per slot and an inverse-position array. Eager and lazy tree
share the same traversal, isolating deferral. Adaptive heap is a strong control,
not a claimed optimal adaptive policy.

The next iteration adds `CoverageTree` and `BlockTree`, bringing the executable
comparison to nine variants. Their separate invariant, O(log G) worst-case
assignment cost and coverage-sensitive claims are in `COVERAGE_MODEL.md`.
`BlockTree` is the same 64-slot group tournament without coverage metadata,
so an apparent improvement cannot be attributed to coverage when grouping alone
explains it.

Before timing: exhaustive tiny sequences and seeded traces against a Vec
reference, including earlier assignments, extension, deletion/reuse, boundary
ticks, empty/padded trees and long time jumps. Timing uses no operation counters;
separate deterministic passes count abstract work. Retain per-run CSV aggregates,
seed/command/compiler/hardware and checksums only. Setup and all cleanup work
must be accounted for, and each collection's exact output verified before timing.

The component leaves hashing, concurrency, user value destruction, actual clock
reads, dynamic allocation/growth, transactions and durability unmeasured. Passing
it is insufficient for a whole-engine performance claim. Tickless wheels and
integer tries remain additional required comparisons before broad superiority.
