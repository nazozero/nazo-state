# Exact selector–capacity tradeoff for record-local decoding

Issue #26, 2026-11-29. This deduction extends the frozen #3 singleton/partition
argument and its two-run upper bound. Pigeonhole, interval covering and packed
runs are established techniques. The exact tradeoff below is new to this
project's recorded results; no worldwide priority claim is made.

## 1. Exact model

There are m fixed slots and a guaranteed live capacity c, with 1 <= c <= m.
Exact keys are (q,h), where h has H possible values. A record contains its
unchanged residue q and opaque native value, not h. Empty cells are canonical.
The physical structure may retain one global selector s in a set of S values.
All other persistent control information is either forbidden or counted in S.
Fixed algorithm tables are permitted and their size must be charged separately.

The restriction in this theorem is **record-local home decoding**:

    D(q,s,i) in {0,...,H-1,invalid}.

An occupied slot i's home depends only on q, s, and i. In particular it cannot
depend on other records, the arrangement of empty cells, a previous transcript,
or the payload. The decoder can be arbitrarily numeric-residue-dependent.
Capacity means every exact-key set of size at most c is representable.
Queries and updates may scan all slots. The lower bound permits unlimited
relocation and arbitrary histories, so it also applies to any movement bound.

These restrictions exclude the contextual rank decoder and canonical-gap
construction developed elsewhere in this study. Their positive results do
not contradict this theorem.

## 2. Homogeneous signature reduction

For one residue q, its complete local signature is the m-by-S table
(D(q,s,i))_(s,i). There are at most (H+1)^(m*S) different signatures. If

    U > (c-1) * (H+1)^(m*S),

there exist c distinct residues with the same signature. This is a sufficient,
usually very loose threshold; it is not asserted to be optimal. An infinite
universe always supplies such a homogeneous set for any fixed finite m,S.

Fix these residues. For each selector s let a_s[h] be the number of slots
assigned home h by their common signature. Invalid slots are not counted, so
sum_h a_s[h] <= m. For any weak composition z of c into H home counts, assign
the c distinct residues the corresponding homes. In selector s this logical
set fits only if z[h] <= a_s[h] for every h. Conversely that condition supplies
an injective placement for this homogeneous set.

Thus static universal capacity implies a finite covering condition:

    every z >= 0 with sum(z)=c is dominated by some a_s >= 0,
    with sum(a_s) <= m.

Unused/invalid capacity can be assigned to any home, so sum(a_s)=m may be
assumed when minimizing the number of such covering vectors.

Conversely any such cover defines a record-local representation for **every**
residue universe: partition slots according to a_s, select a vector dominating
the current home counts, and place each home's distinct residues into its
partition. Lower occupancies extend to a size-c count vector, hence are covered
too. Full reconstruction after each update gives a slow but correct closed
family with at most c surviving identities changing position. The search and
movement costs of that generic upper bound are not being hidden.

Here the generic H-home bound is endpoint support. Executing a cyclic
permutation can require one temporary record and more than c literal transfers;
that scratch and work are charged. It is not the two-vacancy-transfer result
proved separately for the four-slot contextual family. The binary construction
below needs at most one direct survivor transfer and no such permutation cycle.

**Theorem 1 (exact reduction).** For arbitrary residue universes, the minimum
number of selector values for record-local capacity c is exactly the minimum
number of integral m-capacity vectors that dominate every H-part composition
of c. This characterizes representation feasibility, not fast move selection.

## 3. Binary homes: closed formula and a one-movement construction

Set H=2 and let g=m-c. A count vector is determined by k=z[0] in {0,...,c}.
One selector with capacities (a0,a1) covers the integer interval

    max(0,c-a1) <= k <= min(c,a0).

Its cardinality is at most a0+a1-c+1 <= g+1. Covering all c+1 count values
therefore requires

    S >= ceil((c+1)/(m-c+1)).

This is attained. Put S*=ceil((c+1)/(g+1)). For j=0,...,S*-1 choose

    a0(j)=j*(g+1)+g,       a1(j)=m-a0(j).

The corresponding count intervals are [j*(g+1), min(c,j*(g+1)+g)], which
partition {0,...,c}. All capacities are nonnegative because j*(g+1) <= c.

For a stronger dynamic realization, keep all home-0 records in a packed prefix
of length n0, all home-1 records in a packed suffix of length n1, and the
canonical empty gap between them. The within-run order is arbitrary; this is
a multiple-representation family, not canonical placement. Store only

    selector j = floor(n0/(g+1)).

The record-local decoder says home 0 for i<a0(j), home 1 otherwise. To see
that it is exact, write n0=j*(g+1)+r, 0<=r<=g. Then

    n0 <= a0(j),
    m-n1 >= m-(c-n0) = g+n0 >= a0(j).

Every home-0 record lies before the threshold and every home-1 record after it.
The threshold may lie inside the empty gap; it is never necessary to store
its exact boundary remainder. Repeated residues in opposite homes are in
disjoint runs and retain their opaque payload identities.

Insertion at the requested run's inner boundary moves no survivor. Deletion
fills its hole with the inner-boundary record of the same run, if different,
and clears that boundary. It moves at most one survivor. Recompute j from the
new n0. A replacement changes only the target payload, and absent queries,
absent removals and full-capacity failures leave the layout intact. Every
legal request preserves the invariant and admits its exact return value.
Empty initialization has n0=n1=j=0, so arbitrary request sequences are covered.

**Theorem 2 (tight binary tradeoff).** In this record-local model, for arbitrary
residue universes and any survivor-relocation allowance d>=1,

    S_min(m,c)=ceil((c+1)/(m-c+1)),
    b_min(m,c)=ceil(log2(S_min(m,c))).

The lower bound holds without a movement restriction; the upper bound already
uses at most one survivor relocation. No claim for d=0 follows from the upper
bound. The information amount b_min is a logical bit count, not the size of a
Rust usize, a padded control object, or the occupied/empty representation.

Examples:

| m slots | c guaranteed records | S_min selector values | b_min bits |
|---:|---:|---:|---:|
| 4 | 2 | 1 | 0 |
| 4 | 3 | 2 | 1 |
| 4 | 4 | 5 | 3 |
| 8 | 4 | 1 | 0 |
| 8 | 5 | 2 | 1 |
| 8 | 6 | 3 | 2 |
| 8 | 7 | 4 | 2 |
| 8 | 8 | 9 | 4 |

The finite U=4 one-bit full-capacity construction in `s4/` is not contradicted:
four residues need not include a sufficiently large homogeneous signature
class. The zero-bit arbitrary-universe four-slot construction in `orbits/`
is not contradicted either: it uses contextual decoding, outside this model.

## 4. Full capacity for H homes

If c=m, domination z<=a_s together with equal total m forces z=a_s. One
selector covers at most one home-count vector. There are

    binom(m+H-1,H-1)

weak compositions. Theorem 1 therefore gives the exact number of selectors
for static/slow reconstructive full-capacity record-local representations.
For H=2 the stronger one-relocation realization above applies. We do not
claim the same one-relocation bound for H>2. The partial-capacity H>2 covering
problem is retained as a concrete further combinatorial question.

## 5. Complete costs and evidence

Occupancy/Option tags and the fixed slot array remain real physical storage.
The logical home selector is the only extra mutable origin information in
this theorem. Capacity m,c and decoder rule are fixed algorithm parameters.
The arithmetic rule has O(1) description size, not a table growing with U.

Without an extra stored count, obtain n0,n1 by scanning the occupied cells
and the local decoder; this costs O(m). Exact lookup also costs O(m). The
construction promises small movement, not constant total time. One native
record transfer can copy sizeof(record) bytes; a borrowed lookup need not
clone or copy V. Intermediate operations are not externally observable.

Recovery from a completed valid image scans m slots, decodes using the stored
selector, and checks the packed-run invariant. Validating unique residues
within each run costs O(m^2) equality comparisons without extra indexing, or
uses separately charged scratch. Recovery from a torn image is not proved.
Growing/reallocating an array has its own record movement and is not covered
by the fixed-capacity d<=1 bound. Concurrent borrowing and durability remain
later model extensions.

`check_selector_capacity.py` independently checks the integer-cover formula,
all binary packed-count configurations for m<=12, every deletion position,
both insertions, exact payload association, and survivor movement. Its finite
receipt supports the implementation details; the arbitrary-size result rests
on the parameterized proof above, not extrapolation from those cases.

Independent same-team reviews by the S4 and orbit researchers accepted the
signature proof, scope, sufficient universe threshold and full-capacity
special case before this document was written. These are not an external
peer review or a proof-assistant formalization.
