# Re-derived adapter: adaptive covers to immutable causal vectors

Issue #29, 2026-11-29. Fixed parent:
`e4743a0748e783bebbd7746edddb78c878ee7ef4`.

Status: mathematical proof below and an independent finite width-two check.
This is a re-derived composition of established adaptive covering and causal
maximum propagation, not a global novelty claim. It provides neither a new
adaptive-cover bound nor a cheap implementation of an arbitrary adaptive
cover strategy. The specialized width-two transition is a separate input.

## 1. Prior-art boundary

Felsner, *On-Line Chain Partitions of Orders* (1997), Section 4, defines
adaptive chain covering and sketches a forward conversion to online
realizers. [Original author PDF](https://page.math.tu-berlin.de/~felsner/Paper/on-line.pdf).
The adapter below is closely related to that established connection. The
specific immutable integer recurrence, generated-ideal invariant and cost
accounting are proved here rather than attributed to text not found there.
No use is made of its unrestricted converse claim.

Bosek–Micek, *Variants of Online Chain Partition Problem of Posets* (2005),
Section 4, pp.11–12, explicitly gives the width-two adaptive value
`ACP_U(2)=2` and contrasts it with three irreversible chains. [Original
article body](https://www.researchgate.net/publication/220370201_Variants_of_Online_Chain_Partition_Problem_of_Posets),
[publisher record](https://www.sciencedirect.com/science/article/pii/S1571066105051224).
Therefore obtaining two clocks by combining an adaptive two-cover with a
clock adapter is not, on its own, evidence of a new combinatorial bound.

## 2. Assumptions and recurrence

Events arrive as maximal extensions of an immutable partial order. Give each
event e the fresh positive global timestamp t(e), its one-based arrival ID.
An exact parent list P(e) satisfies

    strict_down(e) = union { down(p) : p in P(e) }.

Assume an adaptive cover with a fixed palette {0,...,m-1}. Each event e has
an initial nonempty color set C0(e), then a current nonempty set C_s(e) at
time s. Sets can only shrink. For every color c, events currently retaining
c form a chain. Updates to this adaptive cover have their own cost.

Let the immutable m-word principal vector V(e) be formed as follows:

1. Take the coordinatewise maximum of the parents' vectors, with zero as
   the empty maximum.
2. For each c in C0(e), set coordinate c to t(e).
3. Publish that vector once; never revise it after color removal.

Every inherited coordinate is smaller than t(e), so the assignment is a
monotone increase. In particular max(V(e))=t(e), and V(e)[c]=t(e) for every
color e ever retains. Event vectors are distinct within an arena. The
timestamp does not establish identity across independent arenas.

## 3. Source-maximum identity

For every event y and color c,

    V(y)[c] = max ({ t(q) : q <= y and c in C0(q) } union {0}).

Proof is induction over arrivals. For a color newly assigned to y, y itself
supplies the largest timestamp. For any other color, all contributors lie
in the strict predecessor ideal, which is exactly the union of parent
ideals, so the parents' maximum supplies exactly those contributors.

This is a statement about initial colors. Historical removal does not erase
a contribution from already published vectors. That retained numeric slack
is deliberate.

## 4. One surviving color witnesses every missing dependency

Fix any current time s containing events x and y, and suppose x is not at
most y. Choose any c in the nonempty current set C_s(x). Then

    V(y)[c] < t(x) = V(x)[c].

To prove the strict inequality, suppose an event q<=y initially received c
and t(q)>=t(x). Equality means q=x, contradicting x not<=y. Otherwise q
arrived later than x. Since c still belongs to x now and color sets only
shrink, x retained c when q initially received it. The chain condition at
that time makes x and q comparable, and up-growing arrival forces x<q.
Then x<=q<=y, again a contradiction. Thus every source contributing that
coordinate is older than x; apply the source-maximum identity.

Conversely, x<=y gives V(x)<=V(y) by inclusion of predecessor ideals.
Together these prove exact principal reachability:

    x <= y  if and only if  V(x) <= V(y) coordinatewise.

The proof uses a surviving color, but a query does not need to find or
retain that color. It compares the two immutable vectors directly.

## 5. Generated ideal certificates and max/min operations

Allow ideal certificates to be generated from zero and principal vectors
using coordinatewise maximum and minimum. Interpret those expressions as
empty, principal ideals, set union and set intersection, respectively.

For a generated vector A representing ideal I, maintain the stronger
invariant, for every current event x:

    x in I     implies V(x) <= A;
    x not in I implies A[c] < t(x) for EVERY c in C_s(x).

The base cases are zero and the surviving-color lemma for principal ideals.
For a maximum, membership in at least one operand yields the first clause;
absence from both yields a strict bound in every retained color in both,
which their maximum preserves. For a minimum, membership in both yields
the first clause; absence from at least one supplies a strict bound in
every retained color, which the minimum preserves. This proves the invariant
by structural induction, with the same retained-color set for both operands.

The nonempty retained set and V(x)[c]=t(x) make the negative clause a witness
against V(x)<=A. Therefore

    x in I  if and only if  V(x) <= A.

Both max and min are exact ideal operations on the generated domain. The
proof applies at every later finite time: removing colors retains at least
one witness, and a future event has a fresh timestamp greater than every
coordinate in an already issued certificate. Old certificate bytes need
no rebasing, color lookup, or historical expression tree.

## 6. The domain and alias limitations are essential

Generated encodings need not be unique. Let the first event a have vector
(1,1). An independent second event b can have vector (0,2). Their minimum
(0,1) denotes the empty ideal, as does (0,0). Thus raw equality of vectors
is not semantic equality of ideals. Likewise (0,1) is not componentwise
below (0,0), despite denoting a subset of that empty ideal. Componentwise
inclusion remains sufficient, not necessary, for ideal inclusion.

Arbitrary raw vectors are not automatically safe inputs to the union API.
With those two events, (1,0) and (0,1) both decode as empty using principal
vector comparisons. Their maximum (1,1) contains a. This does not contradict
Section 5: (1,0) is not a permitted generated certificate in that history.
With permanent colors a=0,b=1 it also violates the stronger invariant for a.

Consequently a public constructor, deserializer or cross-arena import must
establish provenance or a valid equivalent representation. A numeric range
check or a tail-symmetry check is insufficient. The present prototype's
private constructors and exact parent handles provide the intended domain.
Recovering trusted certificate records is a separate durability obligation.

Principal event comparison is exact; arbitrary ideal equality/subset is a
different operation. A canonicalization index could restore that operation,
but its metadata and access cost must be charged. The tagged frozen-cut
representation remains a useful control when canonical endpoints matter.

## 7. Honest cost of the generic adapter

For d parents and m dense coordinates, reading and joining their vectors
takes O(md), and overwriting initial colors takes O(|C0(e)|). Materializing
a new dense vector also takes O(m) even for d=0. Thus the general bound is

    O(m * max(1,d) + |C0(e)|),

or O(md+|C0(e)|) when d>=1. A claimed O(md+|C0(e)|) for all d needs an
explicit lazy-zero storage convention; it cannot hide dense initialization
when a source event receives only a few colors. At fixed m=2 the distinction
disappears into O(d+1).

Principal reachability, ideal membership, union and intersection each cost
O(m) word operations. A stored event vector uses m words; retained events
use O(mn) words before payloads, handles, logs, or adaptive-cover state.
These costs exclude the adaptive cover algorithm's own discovery, update,
and representation work. The adapter proves no general small m or cheap
cover maintenance.

## 8. Why the specialized width-two case can avoid an old-color index

Use the already proved permanent-prefix/ordinal-tail adaptive cover: fixed
colors in F=[0,f), both colors available on T=[f,n). Keep only the two top
handles of the frozen color classes and f. Their vectors, or the stronger
coordinate-threshold invariant for generated certificates, test inclusion
of those tops in the exact parent union.

Neither top included rejects width three. One excluded top identifies the
color retained by all old tail events; the new event receives the opposite
color. If both tops are included, the predecessor ideal is all F plus a
tail prefix. It is the whole old presentation exactly when f=n or the
parent union is (n,n). Otherwise the tail binds to color 0 and the new
event to color 1. All tail IDs lie consecutively above F, so its final
top is n, using positive IDs. Updating the two top handles and f needs no
walk over the tail.

Universal arrivals publish (n+1,n+1) and leave the frozen tops unchanged.
Other arrivals overwrite one parent-union coordinate with n+1 and update
the relevant top(s). This implicitly maintains the same adaptive cover;
the proof-only color assignment is not needed to interpret any old vector.
Therefore exact parent insertion is O(d+1) word operations apart from
allocation, with one new two-word principal record and constant manager
metadata updates. Vector growth is amortized unless storage reservation
or an append-record allocation model is stated.

Recovering historical displayed colors is an additional query. Dense or
run-encoded color history can supply it, but that index is optional for
the causal-vector API and should not be silently included or excluded in
a memory comparison. This specialization does not extend automatically
to wider posets, late old-event edges, event deletion or arbitrary changes
of membership.

## 9. Independent finite evidence

`untagged_thresholds.py` imports no team implementation. It directly
enumerates ideals and tests the chain condition on each old complement
to generate all naturally labelled width-at-most-two presentations through
six events. It separately computes a vector transition using only parent
vectors, frozen tops and the tail boundary. It checks both full predecessor
lists and their maximal parent sets.

The run completed inside its 55-second timeout. The retained receipt
`untagged-thresholds-results.json` records:

- Prefix counts by event count: 1, 1, 2, 6, 23, 102, 497 (632 total).
- 20,873 principal reachability comparisons.
- 7,291 ideal encodings.
- 320,652 generated pairwise max/min operations, including alias encodings.
- 52,783 retained historical membership checks.
- 1,207 parent aggregations and 576 rejected width-three extensions.

The checker saturates the generated vector domain, not merely principal
pairs, and verifies both vector comparison and an independently retained
color interpretation. The raw equality/inclusion counterexample remains
an explicit negative control. These finite checks support the proof; they
do not establish worldwide originality, general distributed correctness,
crash safety, or speed superiority.
