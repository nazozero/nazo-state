# An edge homogeneous core forces a balanced-word collision

Date: 2026-11-29 UTC. Human mathematical deduction, separate from the frozen 145-cut experiment. No SAT solver or additional engine implementation was used.

## Claim and scope

In the four-slot, one-survivor-relocation rank-equivariant model, no homogeneous full family can be an edge-type minimal core. Together with `homogeneous-common-center-obstruction.md`, this leaves **two middle-type minimal homogeneous cores** as the only possible homogeneous configuration of a feasible complete family.

The new local statement is more specific: an edge-type homogeneous core forces at least one balanced full home word to have two or more layouts. The resulting layout-count bound is `10+8+7=25>24`.

This excludes another configuration; it does not yet prove that two middle cores cannot be extended to a complete family.

## 1. Normalize an edge core

By complementing all home labels if needed, reversing the residue order for the opposite edge type, and permuting physical positions globally, it suffices to consider

\[
F_{0000}=\{0123,1023\},\qquad
P_{000}=\{013,103\}.
\]

These are whole-family symmetries, not requirements that each selected state equal its image. Order reversal maps insertion gaps and deletion ranks to their reflected counterparts and preserves survivor positions; rank-equivalent membership remains rank-equivalent.

The established edge-core insertion argument gives

\[
|F_{1000}|\ge2.
\]

The run-three uniqueness equivalence gives `|P100|>=2`: if the partial word `100` had a unique layout, then the full word `1000` would have a unique layout as well.

## 2. Assume the balanced word 1100 has a unique full layout

Write that layout as

\[
\eta=(u,v,a,b),
\]

where the four physical positions are distinct.

Every permitted partial layout of home word `100` must support insertion of a new home-1 residue at rank gap 0 and at rank gap 1. Both requests produce home word `1100`, whose assumed unique full layout is `eta`.

The corresponding target vectors of the old records are

\[
T_0(\eta)=(v,a,b),\qquad T_1(\eta)=(u,a,b).
\]

An injective vector within one coordinate of both must keep the last two coordinates equal to `(a,b)`. The first coordinate can only be `u` or `v`, since these are the remaining physical positions. Therefore

\[
P_{100}\subseteq\{(u,a,b),(v,a,b)\}.
\]

The already proved lower bound makes this equality.

## 3. This forces the full 1000 family to two explicit layouts

Take any permitted full layout `pi` of word `1000`. Deleting any of its three home-0 records, at ranks 1, 2, or 3, must reach `P100` with at most one survivor relocation.

Its rank-0 record remains first in every old-record target vector. Its position `pi0` must be either `u` or `v`: otherwise the first-coordinate mismatch consumes the move, and the last two coordinates would have to occupy `a,b`, which is incompatible with `pi0` already occupying one of those positions.

Let `c=pi0 in {u,v}` and let `t` be the other member of `{u,v}`. The last three full positions are a permutation of `(a,b,t)`. To be within one of the partial vector `(c,a,b)`, the three deletion targets require

\[
\pi_2=a\ \text{or}\ \pi_3=b,
\]

\[
\pi_1=a\ \text{or}\ \pi_3=b,
\]

\[
\pi_1=a\ \text{or}\ \pi_2=b.
\]

If `pi3 != b`, the first two conditions would force `pi1=pi2=a`, impossible. Hence `pi3=b`; the last condition then forces `pi1=a`, leaving `pi2=t`.

Consequently

\[
F_{1000}\subseteq\{(u,a,v,b),(v,a,u,b)\}.
\]

Since this full family has at least two layouts, both are permitted and there are no others.

## 4. Bidirectional closure with the homogeneous partial family

Deleting the rank-0 home-1 record from those two full layouts gives old-record target vectors

\[
Q=\{(a,u,b),(a,v,b)\}.
\]

Every target in `Q` must be within one coordinate of some permitted member of

\[
R=P_{000}=\{(0,1,3),(1,0,3)\}.
\]

Conversely, every member of `R` must be able to insert a new smallest home-1 residue into one of the two full `1000` layouts. Thus every member of `R` must be within one coordinate of some member of `Q`. Both directions are required; a one-sided argument would be insufficient here.

If `b != 3`, the last coordinate of each target in `Q` already differs from both vectors in `R`. Its first two coordinates would have to agree exactly with either `(0,1)` or `(1,0)`. For a fixed `a`, at most one of the two different middle values `u,v` can do this. One full layout would therefore lack a valid deletion successor. Hence `b=3`.

Now `a` is one of `0,1,2`.

- If `a=0`, then `{u,v}={1,2}`. Both members of `Q` have first coordinate 0, and neither is within one of `(1,0,3)`. That permitted homogeneous partial state cannot insert the requested smallest home-1 key.
- If `a=1`, the symmetric failure leaves `(0,1,3)` without an insertion successor.
- Therefore `a=2`, forcing `{u,v}={0,1}`.

The assumed unique balanced full layout is thus

\[
\eta=(u,v,2,3)\in\{0123,1023\}.
\]

But both visible permutations already decode as home word `0000`. They cannot also decode as `1100`. This contradicts single-valued exact decoding.

We conclude that `1100` cannot have a unique full layout in the normalized edge case. Coverage therefore gives

\[
\boxed{|F_{1100}|\ge2.}
\]

The reflected edge and complemented-home cases yield the corresponding balanced-word multiplicity by the same whole-family transformations.

## 5. Counting excludes the edge case

An edge homogeneous group requires at least ten full layouts: two for its homogeneous word and at least two for each of the four one-opposite-bit words. Every other homogeneous group requires at least eight layouts by the previously proved classification/common-center argument.

The six balanced words require at least seven layouts in total because the balanced word identified above must be nonunique. All these groups are disjoint home assignments, so their visible full permutations must also be disjoint. Thus

\[
10+8+7=25>24=4!.
\]

No complete rank-equivariant representation family can contain an edge homogeneous core. Nonminimal homogeneous cores were already excluded separately. Both homogeneous cores must therefore be middle-type and have exactly two full and two partial layouts.

## 6. Rank coupling and remaining question

The proof uses the same normalized partial family at multiple insertion gaps and after deleting different actual residue ranks. This is precisely where rank equivariance is needed. It does not apply to an uncoupled finite alphabet where those actual subsets can have different permitted layouts.

The only remaining homogeneous case is middle+middle. Its known lower bound is 22 full layouts, leaving at most two additional full representations. A complete obstruction still needs to account for the mixed-word families within that remaining budget, or a positive construction must satisfy them together with all other update obligations. This note does not assume either outcome.
