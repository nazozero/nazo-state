# Independent supplementary review: exclusion of homogeneous edge cores

Date: 2026-11-29 UTC. This is separate from the already frozen `HOMOGENEOUS_CORE_INDEPENDENT_REVIEW.md`; that report and its audit source/output were not modified.

**Verdict: the proposed edge-elimination proof is correct under the stated rank-equivariant model.** Together with the reviewed common-center and group-budget lemmas, it forces both homogeneous full families to be middle cores. This is a necessary structural theorem; it does not decide the complete model.

This review used elementary coordinate reasoning. No solver, new full-family enumeration, implementation, timing, or tracked-file edit was performed. The argument originated with the same team's formal reviewer and is checked here independently; no priority or storage-algorithm claim is made.

## 1. Notation and setup

Home words list homes in increasing residue-rank order. A full layout `pi=(pi_0,pi_1,pi_2,pi_3)` lists physical positions in that same order. Deleting rank `j` leaves position vector `T_j(pi)`. Eligibility means Hamming distance at most one between the old survivors' position vector and the chosen partial layout. This is the exact surviving-identity movement metric.

Normalize a home-0 edge core to

\[
F_{0000}=\{0123,1023\},\qquad
P_{000}=R=\{013,103\}.
\]

The already verified edge-core lemma forces `|F_1000|>=2`. Suppose, for contradiction, that the balanced home word `1100` has a unique full layout

\[
\eta=(u,v,a,b),\qquad\{u,v,a,b\}=\{0,1,2,3\}.
\]

Every active partial layout for word `100` must support insertion of home 1 at both gaps 0 and 1 into this same `eta`. Rank-equivariance is what imposes both contexts on the same normalized partial family.

## 2. A three-equal-home deletion lemma

For any full layout of word `1000`, consider deletion of the first and last zero, namely ranks 1 and 3:

\[
T_1(\pi)=(\pi_0,\pi_2,\pi_3),\qquad
T_3(\pi)=(\pi_0,\pi_1,\pi_2).
\]

They differ in their final two coordinates. Their only coordinatewise radius-one cross-centers are

\[
(\pi_0,\pi_2,\pi_2),\qquad
(\pi_0,\pi_1,\pi_3).
\]

The former repeats a physical position, so the only injective center is `T_2(pi)`. There are no further centers: changing the common first coordinate would require both differing coordinates to match both vectors, which is impossible.

Therefore, if `P_100` were a singleton `(x,y,z)`, every active full layout of `1000` would have `pi_0=x`, `pi_1=y`, `pi_3=z`; the unused physical position uniquely determines `pi_2`. Thus

\[
|P_{100}|=1\Longrightarrow |F_{1000}|\le1.
\]

Coverage and `|F_1000|>=2` consequently imply `|P_100|>=2`.

## 3. The hypothetical balanced singleton determines the mixed families

For insertion into `eta`, the two required target survivor vectors are

\[
T_0(\eta)=(v,a,b),\qquad T_1(\eta)=(u,a,b).
\]

Their only injective common radius-one centers are these two vectors themselves. Indeed, their last two coordinates must remain `a,b`, and injectivity leaves only `u` or `v` for the first coordinate. Hence

\[
P_{100}\subseteq\{(u,a,b),(v,a,b)\}.
\]

The lower bound from §2 makes this equality.

Take any `pi in F_1000`. Its first position must be `u` or `v`. If it were `a` or `b`, its first coordinate would mismatch both partial layouts; eligibility of even one zero deletion would force its remaining survivor coordinates to be exactly `a,b`, repeating the first position. That contradicts injectivity.

If `pi_0=u`, a deletion vector is eligible for `(v,a,b)` only when its other two coordinates are exactly `a,b`, in which case it is already eligible for `(u,a,b)`. The second partial therefore adds no eligible vectors for this fixed first position. All zero deletions must be within one of the single matching-first-coordinate partial `(u,a,b)`. The lemma in §2 forces

\[
\pi=(u,a,v,b).
\]

The same reasoning with first position `v` gives `(v,a,u,b)`. Since at least two full layouts are required,

\[
\boxed{F_{1000}=\{(u,a,v,b),(v,a,u,b)\}.}
\]

## 4. Mutual closure with the homogeneous partial family forces a collision

Deleting rank 0 from these two full layouts yields

\[
Q=\{(a,u,b),(a,v,b)\}.
\]

Each member of `Q` must be within one of some member of `R={013,103}` because of deletion closure. Conversely, each member of `R` must be within one of some member of `Q` because it must support insertion of a home-1 residue at gap 0. Both directions are needed.

If `b!=3`, the last coordinate already uses the entire distance allowance. The first two coordinates of each `Q` vector must then equal either `01` or `10`. Because their common first coordinate is `a` and their second coordinates are distinct, at most one member of `Q` can do so. Full-to-partial closure fails. Thus `b=3`.

Now `{a,u,v}={0,1,2}`. If `a=0`, neither `Q` member reaches `103`: its first coordinate mismatches, and its middle coordinate cannot be 0. If `a=1`, neither reaches `013` by the symmetric argument. The partial-to-full direction therefore forces `a=2` and `{u,v}={0,1}`.

It follows that

\[
\eta=(u,v,2,3)\in\{0123,1023\}=F_{0000}.
\]

This visible full permutation is already assigned to home word `0000`. It cannot also represent `1100` under the unique visible decoder. The assumed balanced singleton is impossible:

\[
\boxed{|F_{1100}|\ge2.}
\]

## 5. Symmetry and the full-layout budget

The other edge case is covered by **simultaneously reversing residue rank order and physical position labels**. On the normalized four-rank subsystem this preserves the identity full layout and sends the `(23)` edge to `(01)`; for three-record vectors, reverse their coordinate order and replace each physical label `i` by `3-i`. All insertion/deletion gaps are reversed together. This preserves exact survivor movement and the complete set of rank contexts. It is not an assertion that arbitrary residue-rank permutations are symmetries.

Complementing all home bits handles a home-1 edge. Thus an edge core of either home and at either end forces at least one of the six balanced words to have two layouts.

Its own five-word group already costs at least ten full permutations. The other five-word group costs at least eight by the previously reviewed classification/common-center argument. The balanced words now cost at least seven. Therefore any edge core would require

\[
10+8+7=25>24
\]

visible full permutations, contradicting decoder uniqueness.

The common-center theorem had already excluded homogeneous families of size three or more. Consequently:

\[
\boxed{\text{Both homogeneous full families have exactly two layouts, and both are middle cores.}}
\]

Their corresponding homogeneous three-record families are the forced two-layout partial cores, after the respective physical-position symmetries. The existing lower bound of 22 full visible permutations leaves at most two additional layouts beyond the displayed group minima. Their relative physical alignment, mixed-home deletion/insertion obligations, repeated residues and lower occupancies remain unresolved by this argument. No complete infeasibility verdict follows here.
