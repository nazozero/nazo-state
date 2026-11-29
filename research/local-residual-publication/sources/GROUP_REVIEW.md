# Fixed leaf group: independent parameter and cost review

Issue #25, direct mathematical extension of `CHORD_REVIEW.md` and the local-seal
coverage theorem. This review examines the proposed parameterized construction;
it does not certify uninspected Rust, a new experiment, unrestricted transactions
or worldwide originality. No new web search or experiment was performed.

**Qualified result:** the construction and exact support formula are correct
under the following fixed-layout, single serial writer grammar. The new cell
provides observation support for a predetermined group at a real storage and
discovery cost. Arbitrary prepared scalar assignments within that group are
covered; arbitrary unknown groups are not.

## 1. Residual and kernel checks

Let G be a nonempty fixed set of distinct visible tree leaves, m=|G|, with
hidden root h. The new cell f has binary decoder column

```
b = sum_(v in G) e_v + (m mod 2) e_h.
```

The root term for odd m is essential: it makes the column's total parity zero
and therefore places b in the tree incidence image. The unique tree vector
`p=B^-1 b` is the parity of group members below each edge. For prepared deltas
delta_v, define the balanced residual

```
r = sum_(v in G) delta_v e_v + (XOR_(v in G) delta_v) e_h.
q0 = B^-1 r.
```

Each q0 edge is the XOR of deltas in its child-side subtree. All additions act
coordinatewise on the scalar XOR word. With A=[B|b],

```
q_epsilon = (q0 XOR epsilon*p, epsilon),
A q_epsilon = r.
```

For exactly this one added cell these are all repairs of r, because the tree
part is uniquely determined once the new cell's coefficient is specified.
This is the familiar linear-code kernel freedom; the intended contribution is
its use to choose physical support and a locally observed final commit cell.

## 2. Local publication checks

Install every nonzero tree component once, then install f with nonzero epsilon
and the seal. The visible residual is a subset of G, which is entirely covered
by f. The general local-seal theorem applies directly, including when some
members have zero requested delta. It does not require a two-entry column or
uniform tree corrections.

Keep one common serial fresh generation domain across every admitted operation,
nonwrapping whole-word identities, no cleanup or abort, and complete immutable
query rows. Old terms can be absorbed lazily only because the previous operation
finished. A larger local generation reveals an overwritten old seal; a seal at
a smaller generation cannot certify a newer pending term. Hidden h is excluded
from public queries even when its row degree grows with odd-sized groups.

For each nonzero request q0 is nonzero, by injectivity of B and visibility of
the requested leaf deltas. When q0 is zero, all deltas are zero: normalize to a
no-op and install nothing. Installing a gratuitous nonzero kernel repair for
that case is unnecessary and is outside the stated no-op policy.

## 3. Exact support and its boundaries

Define

```
S = {e : p_e=1},
F = |{e : p_e=0 and q0_e != 0}|.
```

For a nonzero epsilon, its exact coded-cell store count is

```
1 + F + |S| - |{e in S : q0_e=epsilon}|.
```

The minimizing epsilon is a **nonzero** value of maximal frequency among
`q0_e, e in S`; an overall mode of zero is not admissible. For a non-noop leaf
group request there is always a nonzero candidate: a changed member's own leaf
edge has p=1 and q0=delta_v != 0. The minimum is exact for this single added
cell, final-nonzero-f grammar, with each nonzero component installed once.
Multiple added-cell kernel parameters, ordinary single-target routing, alternate
commit rules and other representations are outside this optimization claim.

There is a useful exact limit on the one-store case:

> One store occurs if and only if every group delta equals the same nonzero
> epsilon.

Sufficiency follows from q0=epsilon*p. Necessity follows from each member's
leaf edge, where p=1 and q0=delta_v. Thus one store represents a uniform XOR
transformation of the group, a one-scalar-parameter family. It does not encode
an arbitrary new m-value tuple into one scalar cell. A nonuniform prepared
assignment requires tree compensation.

## 4. Costs and comparison limits

One added 64-bit tuple and one extra coded-symbol observation per member are
real costs. Fixed disjoint leaf groups give public leaf degree two and retain
the at-most-three public coded-symbol limit. Group-to-cell and member-to-cell
discovery, group membership storage and writer preparation are additional.
An arbitrary membership table is not free merely because its lookup is
immutable. All readers in a group share the same cell; no timing or contention
advantage follows from the symbol count.

Preparing deltas requires obtaining the current logical operands or an explicitly
provided transformation that avoids those reads. Computing q0, subtree parity,
the nonzero frequency counts, the installation support and old-word absorption
must be charged. A direct whole-tree preparation can cost O(N); a smaller
method needs its own specified data structure and proof. The support formula
counts publication stores, not this complete work. Full-word double collection
still counts two loads per coded symbol per attempt, plus mapping and retries.

Five independent 16-bit logical values exceed one direct 64-bit packed tuple,
so this group case extends beyond the earlier two-value packing comparison.
Nevertheless, its compensation cells hold the nonuniform information, and its
one-store case is only the uniform-delta family proved above. It establishes
no hardware speedup or general atomic primitive. Fixed support, native value
lifetime, FnOnce preparation, dynamic layout, tag exhaustion and conflicting
writers remain distinct problems. No per-operation descriptor pool is required
by this scalar representation, but the permanent group cell and its directory
are still persistent publication information.

Any forthcoming finite group checker must report coherent algebra images
separately from interleaved reader validation and Rust histories. This review
does not upgrade those later evidence stages in advance.
