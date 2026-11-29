# Dependency frontiers: prior art and the online gap

Audit date: 2026-11-29 (UTC). This note supports the independent
cross-track audit #21. It does not modify or complete any original track.

## What is already known

R. P. Dilworth, *A Decomposition Theorem for Partially Ordered Sets*, Annals
of Mathematics 51(1), 1950, 161–166, Theorem 1.1, identifies finite poset
width with minimum chain-partition size. Theorem 1.2 gives the associated
finite distributive-lattice embedding result. The original paper's own
first-page footnote distinguishes chain partition from Dushnik–Miller
order dimension. These facts are prior art, not a new Nazo-State theorem.

Primary full text inspected: <https://mathweb.ucsd.edu/~asuk/dilworth.pdf>,
especially printed p.161, Theorems 1.1/1.2 and the footnote, and the final
embedding argument on p.166. The scan's middle pages are poorly extracted;
this audit does not claim an independent replay of its entire proof.

For a fixed dependency poset P, downward-closed visible/durable sets are
order ideals. If A is an antichain of size w, the map

    S subset A -> downarrow S

is injective: `(downarrow S) intersect A = S`. Thus there are at least
2^w ideals. A fixed-length binary encoding that must distinguish every
ideal needs at least w bits in total. This elementary counting consequence
does not establish w machine words, w atomics, or a per-operation lower
bound. Nor does it prove every implementation must make every ideal
reachable: forcing a total publication order deliberately removes choices.

A partition into w chains represents each ideal by a vector of chain-prefix
lengths, with cross-chain dependencies restricting which vectors are legal.
The lower bound on the number of such *fixed chain streams* applies only
when every stream is a chain and every ideal must remain expressible.
It is not a general vector-dimension theorem. An n-element antichain has
width n but, for n >= 2, order dimension 2: two opposite total orders
intersect to give the antichain. It still has 2^n distinct ideals.

Charron-Bost's *Concerning the size of logical clocks in distributed
systems*, Information Processing Letters 39(1), 1991, 11–16,
DOI <https://doi.org/10.1016/0020-0190(91)90055-M>, is the relevant logical
clock antecedent. This audit located the original publisher record and
author bibliography but not accessible complete article text. Accordingly,
do not attribute a sharpened theorem or proof inspection to that paper here.
The width-versus-dimension distinction above is established directly by the
displayed antichain example and Dilworth's original footnote.

## A concrete gap: a static optimum is not an online protocol

Stefan Felsner, *On-Line Chain Partitions of Orders*, Theoretical Computer
Science 175 (1997), 283–292, studies irrevocable chain assignments. Its
author's precursor, Report B 94-21 (December 1994), states the matching
upper and lower bound `w(w+1)/2` for **up-growing** orders: each arriving
element is maximal when presented. This differs from arbitrary arrival,
where width two can require five chains. Neither result should be silently
transferred to a model that allows relabeling, future knowledge, restricted
dependencies, merging streams, or delaying admission.

Primary author record and original abstract inspected:
<https://www.inf.fu-berlin.de/inst/pubs/tr-b-94-21.abstract.html>.
Author publication list:
<https://page.math.tu-berlin.de/~felsner/publist.html>.
The journal endpoint returned HTTP 403, but the author's full original PDF
was subsequently located and read:
<https://page.math.tu-berlin.de/~felsner/Paper/on-line.pdf>.
The inspected scope is the model definition, Theorem 3 and its recursive
private-color lower-bound construction, and Section 3.2's upper-bound
invariant. The latter keeps highest maximum antichains, virtual colors,
and matchings between antichains while leaving actual old chain assignments
unchanged. This is a constructive tool, not only a negative bound. It
suggests separating stable event identities from a mutable active-frontier
certificate. Whether that separation is compact, cheap to maintain, and
durable is an additional research problem, not a consequence of the paper.

For broader context, Bosek–Krawczyk's original 2021 article,
*On-line partitioning of width w posets into w^{O(log log w)} chains*,
European Journal of Combinatorics 91, 103202,
<https://www.sciencedirect.com/science/article/pii/S0195669820301232>,
defines the irrevocable arbitrary-arrival model and, in Theorem 1.5,
records the exact up-growing result. Its asymptotic algorithm is not being
recommended as an engine implementation.

## Independent four-element witness

The following argument is enough to refute an online assertion of
"width two always needs only two irrevocable streams":

1. Present incomparable a and b. Two chains are required.
2. Present c above both a and b. If a third chain is opened, the assertion
   has already failed. Otherwise suppose c is appended to a's chain.
3. Present d above a, incomparable with b and c. It is a new maximal
   element. The complete poset still has width two, but neither current
   chain top, c or b, can precede d, so a third chain is necessary.

If c was assigned to b's chain, exchange a and b in step 3. This is an
adaptive adversary against every two-chain choice, not one unfavorable
greedy run. A valid offline partition is `{a,d}`, `{b,c}`. Moving c to the
other stream repairs the partition, and exposes exactly the missing cost:
what must change in already published prefix positions, readers, commit
certificates, and recovery records when that reassignment occurs?

`verify_online_chain_witness.py` independently enumerates the antichains,
checks each presented prefix, checks each legal two-chain assignment for c,
and verifies the repaired offline partition. Its JSON output is retained.

## Research task suggested by the new cross-track connection

Link #2/#7's dependency-scoped durability to #17's static dependency
certificates and #3/#14's recourse/history cost. Model the *actual* arrival
process before choosing an algorithm: when do dependencies become final,
does a transaction arrive as a maximal node, and may a previously chosen
stream change after publication? A finite-stage result is valuable even
before implementing an engine.

First target: for width w, permit at most r old-event reassignments per
arrival and ask for the minimum number of streams plus the exact update
support of all affected frontier descriptors. Count archived descriptors,
aliases, stream segments, stale handles, and recovery evidence as state.
The case w=2, r=1 is a small constructive starting point, not a claim that
one reassignment suffices for every arrival sequence. A persistent
indirection scheme may avoid rewriting all clients but must expose its
extra reads, retention, and crash semantics.

Acceptance should be staged: a proved online combinatorial tradeoff and
complete finite adversaries first; an explicit certificate-maintenance
algorithm second; concurrency and durable-publication proofs later. The
ultimate engine comparison remains unchanged, but lack of an immediately
fast implementation does not eliminate this scientific question.
