# Independent review: permanent colors and historical ideal certificates

Issue #29, 2026-11-29. Fixed parent:
`e4743a0748e783bebbd7746edddb78c878ee7ef4`.
Scope: the current isolated team's `frozen_cuts.rs` and mathematical proposal;
primary sources listed below. No concurrent research branch was consulted.
This review does not claim worldwide novelty.

## Verdict and exact model

The tagged frozen-cut proposal is mathematically sound under the stated
sequential, append-only, up-growing width-at-most-two model. The substantive
invariant is permanent assignment of a prefix, with a trailing ordinal chain
whose color has not yet been made permanent. The distinction between an
event's own causal ideal and the chronological prefix ending at that event is
essential. The Rust prototype keeps those separately and includes the
incomparable-parent regression.

This review uses zero-based event IDs and half-open prefixes:
`Prefix(k) = {0,...,k-1}`. The Rust enum instead uses an inclusive endpoint;
its `Prefix(e)` corresponds to this document's `Prefix(e+1)`. A cut coordinate
here is zero for empty, otherwise one plus an actual event ID. This removes
sentinel ambiguity from the proof; it is not a requested code change.

At a current presentation of n events, let F=[0,f) be permanently colored
with colors 0 and 1, each color class a chain. Let T=[f,n) be a chain of
ordinal singleton components, all above F. Every nontrivial incomparability
component is entirely in F. After the first such component exists, the
maxima of the two global frozen color classes are precisely the two top
corners of the last nontrivial component, hence incomparable.

Required model assumptions are explicit:

- Old order relations never change. New elements are maximal, with exact
  predecessor ideal equal to the union of the supplied parents' causal ideals.
- IDs belong to one arena, increase strictly, and are not reused.
- Event causal certificates, and the color information needed by their
  decoder, remain available for the retained-query contract.
- The abstract state is observed consistently. Concurrent publication and
  crash recovery require additional implementation arguments.

## 1. Why all ideals have one of the two forms

If an ideal contains any t in T, it contains F and all earlier elements of T.
It is consequently an exact chronological prefix [0,k). If it excludes T,
its intersection with either frozen color chain is a prefix of that chain.
The two latest included event IDs, or empty sentinels, encode it.

For a valid frozen pair c=(c0,c1), membership of e is

    e < f and e+1 <= c[color(e)].

The pair describes chain prefixes, not arbitrary reachability discovery.
Every ideal is representable, but not every numerically well-typed pair is
an ideal; cross-chain prerequisites matter. Section 4 gives the precise
validation criterion.

## 2. Old certificates and mixed operations

A published `Prefix(k)` means e<k forever. Its meaning does not depend on
the later color chosen for e. A frozen certificate uses permanent colors
only. Later finalized events have larger IDs than its endpoints, so they
cannot enter its denotation. Thus old certificate meaning is unchanged
without retaining old chain layouts, ropes, or epochs.

For each permanently finalized event e, retain its color and the latest
event of the other color before e. The latest event of its own color in the
chronological prefix through e is e itself. This is sufficient to recover
the two cumulative prefix endpoints in one indexed row lookup; two full
cumulative coordinates per row are unnecessary.

Normalize `Prefix(k)` only when k<=f: replace it by the cumulative endpoints
for [0,k). Handle k=0 as the empty pair. A prefix that still reaches T has
k>f and contains every frozen ideal. After this normalization the complete
operation table is:

| Inputs | Union | Intersection |
| --- | --- | --- |
| Two frozen pairs | Coordinatewise maximum | Coordinatewise minimum |
| Two prefixes reaching T | Larger prefix | Smaller prefix |
| One prefix reaching T, one frozen pair | The prefix | The frozen pair |

The first row is exact because the frozen chains do not change. The other
rows follow from ordinal domination, not a generic property of unrelated
chain covers. Both union and intersection of ideals remain ideals.

Dense ID indexing gives constant-time membership, normalization, union and
intersection. Immutable run indexing replaces the row lookup with a
predecessor search and gives logarithmic lookup in the number of runs. These
are different cost contracts and should be reported separately.

### Causal closure is not a cumulative prefix row

Let a and b be incomparable in arrival order a,b. The cumulative row at b
represents {a,b}; the principal ideal of b is {b}. A new c with sole parent b
must receive {b,c}, not {a,b,c}. Therefore parent aggregation must use the
stored principal certificate of b. The cumulative row is used to interpret
an explicitly chronological prefix only. This is the primary semantic trap
found during the audit; the prototype has a dedicated regression for it.

## 3. Exact parent aggregation and width rejection

Union the principal certificate of each borrowed parent. Duplicated or
redundant parents do not change the result, but their reads still count in d.
An input certificate reaching the current live tail dominates all frozen
inputs; otherwise normalized componentwise maxima suffice.

If a nontrivial frozen component exists, test its two top corners against
the resulting ideal D. If neither is in D, these two corners and the new x
are a three-element antichain, so the input is rejected before mutation. If
exactly one is in D, its whole frozen color chain is in D, all earlier serial
components are in D, and the complement of D consists of a suffix of the
other color together with all T. That complement is a chain. If both are
in D, all F is in D and the complement is only a suffix of T. Thus the two
tests are also sufficient for width at most two, given a valid exact ideal.
With no nontrivial component, the old presentation is a chain and every
ideal extension has width at most two.

When x is above all old events, it extends T and gets a prefix certificate.
Otherwise all existing T and x are finalized:

- If x touches the active nontrivial component, every element of T is
  incomparable with x. Bind T to the touched side's color and x to the
  opposite color. No old frozen color changes.
- If x touches only a nonempty suffix of T, bind all T to color 0 and x
  to color 1. The initial segment of T lies below x; the suffix plus x is
  the new last nontrivial component. The old component becomes sealed.

Every event is finalized once at most. For t previously uncolored events,
dense maintenance costs O(d+t+1), and a sequence costs O(n+sum d). A single
insertion can require Theta(n) row initialization. Calling it worst-case
O(d+1) would be false. Run encoding adds at most two color runs per
nonuniversal insertion, with O((d+1) log(R+1)) comparison work for indexed
operations. Allocation growth and retained principal certificates still
count; two new run records do not mean only two total stored words.

## 4. Proposition: validating supplied canonical endpoint pairs

The current Rust prototype does not expose arbitrary certificate constructors.
For a future serialized or public endpoint API, the following criterion is
useful and does not assume the desired ideal property.

Take a candidate pair c. Require each nonempty c_b to name a finalized event
p_b of color b in this arena. Let S be the union of the two chain prefixes
ending at those endpoints. Then S is an ideal if and only if

    down(p_b) is contained in S for every nonempty endpoint p_b.

Necessity follows because each endpoint belongs to S. For sufficiency, any
e in S lies below its same-color endpoint p_b. Every predecessor of e is
therefore in down(p_b), hence in S. This proves downward closure.

Each endpoint's principal certificate was already independently issued.
Because the endpoint is finalized, normalize its principal certificate to
frozen cuts and check coordinatewise inclusion in c. At most two color
lookups and two certificate normalizations are needed. Cost is O(1) for the
dense index and O(log(R+1)) for the run index. Empty pairs are valid. A
chronological prefix is valid when its bound is within the arena horizon.

This is structural validation relative to a trusted retained causal table.
It is not cryptographic authenticity, proof of the table's recovered bytes,
or authorization to use an event from another arena. It also presupposes
canonical color endpoints; arbitrary numeric thresholds need a different
normalization or validity contract.

## 5. Rust review scope

Read `frozen_cuts.rs`, including `ColorIndex`, insertion, retained snapshots,
and the causal-versus-chronological regression. No code was changed by this
reviewer. The implementation matches the above invariants:

- `Row { color, other }` is enough to reconstruct prefix endpoints.
- `events` stores principal certificates separately from `ColorIndex`.
- Rejected unknown parents and the width-three case precede index mutation.
- The early numeric bound in frozen membership avoids reading an unfinalized
  row: a valid frozen endpoint always lies below the finalized watermark.
- Historical display colors use the old snapshot's finalized watermark;
  later binding does not retrospectively change the display's old convention.

No additional correctness defect was identified in this read. This is an
independent argument and code review, not a compiler or exhaustive test
receipt. The team's separate checker supplies those finite checks. The
claims are for the sequential prototype; it does not establish a shared
memory protocol, transaction serializability, durable publication, or safe
history retirement.

## 6. Closest prior art and comparison that must accompany the result

Felsner's *On-Line Chain Partitions of Orders* (1997), Section 2 and Lemma 1,
already supply the serial-component geometry and rigid bipartitions. Its
Section 3 gives three irreversible chains for width-two up-growing inputs.
Section 4 defines adaptive covers and sketches a conversion to online
realizers. [Original author PDF](https://page.math.tu-berlin.de/~felsner/Paper/on-line.pdf).

Bosek–Micek's *Variants of Online Chain Partition Problem of Posets* (2005),
Section 4, printed pp.11–12, explicitly states `ACP_U(2)=2`. Its model assigns
nonempty color sets that may only shrink. The present live tail can receive
{0,1}, with one color removed on finalization, so the underlying two-chain
deferred assignment is already within that known model. [Original article
body](https://www.researchgate.net/publication/220370201_Variants_of_Online_Chain_Partition_Problem_of_Posets),
[publisher record](https://www.sciencedirect.com/science/article/pii/S1571066105051224).

The distinct 2006 Bosek–Micek paper distinguishes static single-color points
from a dynamic multi-color region. [Original publisher PDF](https://dmtcs.episciences.org/articles/3473/download),
pp.38–42. Therefore neither deferred coloring nor a static/dynamic split is
by itself new. The retained exact ideal API and its proved costs are the
appropriate repository-level contribution to assess.

The following comparison is a deduction from those controls and the present
proof, not a benchmark:

| Mechanism | What is already available or proved | Relevant cost or limitation |
| --- | --- | --- |
| Three irrevocable chains | Stable chain assignment for width two; ordinary three-coordinate ideal cuts | Already constant-dimensional membership and O(n) metadata; no need to revise event assignment |
| Known adaptive two-chain cover | Two shrinking color sets suffice for width two | Existence alone does not specify this stored historical-certificate interface |
| Tagged frozen cuts, dense | Exact two-color endpoints plus stable chronological-prefix certificates; O(1) ideal operations | Principal certificate, color/other row, IDs and state all count; Theta(t) finalization bursts; O(n) retained data |
| Tagged frozen cuts, runs | At most two immutable color-run records per nonuniversal insertion | Logarithmic indexed queries; event certificates still linear in number of events |

Thus this is not presently an asymptotic query/space improvement over the
known three-chain control. Two endpoint coordinates can coexist with greater
total metadata. The useful demonstrated capability is an exact two-color
historical interface despite delayed permanent assignment, with a simple
costed implementation. A speed, memory, or scheduling benefit requires a
matched implementation and contract; none is asserted here.

## 7. Remaining boundaries

The old-prefix decoder relies on retained event/color data. O(n) storage is
not history elimination. Retiring a row or renumbering an ID needs a theorem
about the remaining query language, plus a recovery policy. Late insertion
of an edge between old events falls outside the model and can change old
certificate meaning. An arbitrary state-space dependency graph may have
unbounded width, or may not arrive as immutable maximal extensions.

Parallel readers need a consistent finalized watermark and readable rows.
Durable certificates need recoverable causal records and index interpretation,
including an ordering protocol for publication. These are separate from the
finite-poset proof. The known logging controls in `PRIOR_ART.md` are useful
comparisons only after their observation contracts are matched.

## 8. New simplification under investigation: untagged thresholds

The hostile review produced a further candidate, recorded before testing.
Replace `Prefix(k)` by the equal pair (k,k), and allow a cut coordinate to be
a numeric arrival-ID threshold rather than an actual same-color endpoint.
For every retained certificate at current boundary f, require

    max(c0,c1)>f implies c0=c1.

This invariant is closed under coordinatewise maximum and minimum. It makes
membership of every live-tail event independent of its future color: either
both thresholds are below the tail, or the thresholds are equal. Finalizing
that event therefore does not alter old denotation. A principal certificate
can be issued as the maximum of parent vectors, then overwritten with the
fresh arrival ID in the new event's assigned color; a universal event uses
the fresh ID in both coordinates.

This may remove tags and cumulative-prefix rebasing for a narrower API of
principal reachability, ideal membership, union and intersection. It must not
silently use raw vector equality or inclusion as semantic ideal equality or
inclusion. Already, a=(1,1) followed by independent b=(0,2) has coordinatewise
meet (0,1), which denotes the empty ideal just like (0,0). The two byte pairs
differ and (0,1) is not componentwise at most (0,0). This negative control
survives even when both vectors were generated by valid max/min operations.

A generic adaptive-cover-to-clock argument has now been proved separately
in `ADAPTIVE_CLOCKS.md`, including the same-surviving-color invariant needed
for generated ideal unions. The independent checker passed all width-two
presentations through six events and saturated the generated max/min domain;
its saved receipt records 320,652 pair operations. That adapter is closely
related to Felsner Section 4's established forward construction. No novelty
is claimed for an adapter assembled from known adaptive covering and
coordinatewise causal propagation. Public arbitrary raw vectors remain
outside the proved domain: (1,0) and (0,1) can both decode as empty while
their maximum (1,1) contains the first event.
