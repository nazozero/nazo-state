# Independent supplementary review: middle cores exhaust the full-layout budget

Date: 2026-11-29 UTC. Separate from the frozen common-center and edge-core reviews. No tracked files, earlier review artifacts, or audit outputs were modified.

**Verdict:** the proposed middle-core argument is correct. It forces the balanced words `0110` and `1001` to have at least two full layouts. Together with the preceding necessary bounds, all 24 distinct-residue full visible permutations are consumed, and every full home-word multiplicity is fixed. This still does not prove complete feasibility or impossibility.

The argument was proposed by the same team's formal reviewer and checked independently here by explicit coordinate reasoning. No new computation, solver, full-family search, timing, or implementation was required.

## 1. Conventions and the reviewed middle core

Home words follow increasing residue-rank order. Position tuples list the physical position of each rank. Deletion of rank `j` produces `T_j(pi)`; an operation may change at most one surviving exact identity's position.

By physical normalization, use the home-0 middle core

\[
F_{0000}=\{0123,0213\},\qquad P_{000}=R=\{013,023\}.
\]

The already reviewed core argument gives

\[
|F_{0100}|\ge2,\qquad |F_{0010}|\ge2.
\]

Any partial vector eligible for `R` must have first coordinate 0 **or** last coordinate 3. This is a necessary condition: if both differ, at least two survivors move. It is not assumed sufficient.

## 2. The mixed partial family P_010 cannot be a singleton

Suppose `P_010={p}` with `p=(u,v,w)`, and let `z` be its unused physical position.

For `F_0100`, deletion of either rank 2 or rank 3 must reach this same `p`. The two deletion vectors share their first two coordinates and differ only in the last. Their common injective radius-one centers retain those first coordinates and select one of the two remaining positions. Thus every active full layout is one of

\[
(u,v,w,z),\qquad (u,v,z,w).
\]

Both must occur because `|F_0100|>=2`.

For `F_0010`, deleting either rank 0 or rank 1 similarly forces exactly the two layouts

\[
(u,z,v,w),\qquad (z,u,v,w),
\]

again both active because its multiplicity is at least two.

Deleting the unique home-1 record from these four layouts produces the three distinct survivor vectors

\[
(u,w,z),\qquad (u,z,w),\qquad (z,u,w).
\]

Each must reach `R`. The necessary first-or-last condition yields

\[
(u=0\lor z=3),\quad
(u=0\lor w=3),\quad
(z=0\lor w=3).
\]

If `u!=0`, the first two force `z=w=3`, violating distinctness. Hence `u=0`; then `z!=0`, so the third forces `w=3`. Therefore `p=(0,v,3)` is either `013` or `023`.

That visible partial layout is already assigned to home word `000`, and cannot also represent `010`. This decoder collision refutes the assumed singleton. By coverage,

\[
\boxed{|P_{010}|\ge2.}
\]

## 3. A hypothetical unique 0110 layout determines P_010

Assume `F_0110` consists of a single layout

\[
\eta=(u,v,w,z),\qquad\{u,v,w,z\}=\{0,1,2,3\}.
\]

Every active partial of word `010` must support inserting home 1 at either internal gap 1 or 2 into this same target. The survivor vectors are

\[
T_1(\eta)=(u,w,z),\qquad T_2(\eta)=(u,v,z).
\]

Their only injective common radius-one centers are those same vectors. The first and last coordinates must remain fixed; the middle coordinate must be one of the two unused positions. Together with §2 this gives

\[
\boxed{P_{010}=\{(u,v,z),(u,w,z)\}.}
\]

## 4. The two internal single-opposite full families force u=0 and z=3

Take `pi in F_0100`. Both deletions of ranks 2 and 3 must reach the displayed `P_010`. If `pi_0!=u`, that first-coordinate mismatch consumes the whole movement allowance, so both remaining last coordinates would have to equal `z`; this would force `pi_2=pi_3`. Thus `pi_0=u`.

Its second position must be `v` or `w`. The only alternative unused value is `z`, which would require another surviving coordinate to be `z` to match either partial. The four resulting full permutations are the arrangements beginning with `uv` or `uw`. One is `eta`, which is unavailable because it already represents the different home word `0110`. Consequently

\[
F_{0100}\subseteq
\{(u,v,z,w),(u,w,v,z),(u,w,z,v)\}.
\]

Deleting the unique home-1 record from these candidates leaves vectors with common first coordinate `u` and pairwise distinct last coordinates `w,z,v`. If `u!=0`, eligibility for `R` would require the last coordinate to be 3, allowing at most one candidate. Since at least two full layouts are active,

\[
u=0.
\]

The analogous argument for `F_0010` uses deletion of ranks 0 and 1 into `P_010`. If its final coordinate differed from `z`, both earlier surviving first coordinates would have to equal `u`, violating injectivity. Its final coordinate is therefore `z`, and its home-1 position is `v` or `w`. Excluding `eta` gives

\[
F_{0010}\subseteq
\{(v,u,w,z),(u,w,v,z),(w,u,v,z)\}.
\]

Deleting the unique home-1 record now leaves vectors with common last coordinate `z` and pairwise distinct first coordinates `v,u,w`. If `z!=3`, at most one could have the required first coordinate 0. Its multiplicity is at least two, so

\[
z=3.
\]

The remaining values are `{v,w}={1,2}`. Therefore the forced `P_010` is exactly `{013,023}=P_000`, violating decoder uniqueness. The assumed unique balanced full layout is impossible:

\[
\boxed{|F_{0110}|\ge2.}
\]

The home-1 homogeneous family is also a middle core, though its physical alignment may differ. Apply the same argument after complementing all home bits and normalizing its positions. The conclusion concerns the home word, independent of that physical alignment:

\[
\boxed{|F_{1001}|\ge2.}
\]

## 5. Exact full-word multiplicities in any putative complete representation

The two five-word groups around `0000` and `1111` cost at least eight layouts each. The six balanced words cost at least eight because `0110` and `1001` need two apiece. Thus at least `8+8+8=24` full visible permutations are required, and exactly 24 are available.

Decoder uniqueness forces all these lower bounds to be tight:

| Full home words | Number of words | Required layouts per word |
|---|---:|---:|
| `0000`, `1111` | 2 | Exactly 2 |
| `0100`, `0010`, `1011`, `1101` | 4 | Exactly 2 |
| `0110`, `1001` | 2 | Exactly 2 |
| `1000`, `0001`, `0111`, `1110` | 4 | Exactly 1 |
| `1100`, `0011`, `0101`, `1010` | 4 | Exactly 1 |

The eight double-layout words consume 16 permutations and the eight singleton words consume eight. No full visible permutation can remain unused or be assigned a second interpretation.

The proof depends on uniform rank-equivariant membership, exact survivor positions, closure for every indicated insertion/deletion, and a unique decoder. It does not grant arithmetic changes to residues or information from opaque values. It does not apply to unrestricted finite-alphabet representations that use different layouts for different actual surviving residue subsets.

Remaining question: can the prescribed singleton and double-layout families coexist with the two independently positioned homogeneous middle cores and every omitted operation? A contradiction or complete witness for that question still requires a separate argument. The exact budget is a strong necessary condition, not a completed full-model verdict.
