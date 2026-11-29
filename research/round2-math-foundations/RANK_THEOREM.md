# Four slots cannot encode one hidden home bit with one survivor relocation under uniform rank equivariance

Date: 2026-11-29 UTC. This is a self-contained **analytic impossibility proof** for the model stated below. It consolidates the earlier homogeneous-core, common-center, and edge-core deductions and adds the final mixed-word contradiction. No SAT verdict is used in the proof.

The central statement is a finite combinatorial theorem about the distinct-residue layers of occupancy three and four. Its application to a storage representation requires the stated rank-equivariance hypothesis. The proof permits multiple layouts of the same logical keyset; no step assumes a unique representation unless uniqueness has first been derived.

## 1. Model, notation, and the theorem

There are four physical positions, numbered `0,1,2,3`. A key consists of a residue `q` in a totally ordered universe containing at least four distinct residues and a home bit `h` in `{0,1}`. The visible representation stores the residues, their physical positions, and which positions are empty. The home assignments must be recovered from that visible representation. Values are opaque and do not supply extra encoding space.

A permitted representation family contains empty and is closed under legal insertion and deletion. Insertion is requested only below capacity; deletion names a present exact key. At most one **surviving exact key** may change physical position during either operation. Placing the new key and erasing the deleted key do not count as survivor relocations. Survivor identity is `(q,h)`, including when an operation changes its normalized rank.

Uniform rank equivariance means that membership of a state in the permitted family depends only on the increasing ranks of its used residues, their homes, and their physical positions. Increasing relabelings between finite used residue subsets preserve permitted membership. This is stronger than saying that a program uses comparisons or that the increasing permutations of one fixed finite alphabet preserve membership. The latter condition alone would be vacuous.

The proof uses only states whose residues are all distinct. For such a state, its **home word** lists the home bits in increasing residue order.

- For a four-bit word `w`, let `F_w` be its permitted full layouts. A layout `pi=(pi0,pi1,pi2,pi3)` maps increasing residue rank to physical position, so it is a permutation of `0,1,2,3`.
- For a three-bit word `v`, let `P_v` be its permitted three-record layouts. A layout `p=(p0,p1,p2)` is an injective three-coordinate vector of physical positions. The omitted position is the hole.
- Let `T_j(pi)` be the three-vector obtained by deleting coordinate `j` from `pi`.
- Let `d(a,b)` denote coordinate Hamming distance: the number of coordinates at which `a` and `b` differ.

If deleting bit `j` from `w` gives `v`, then the necessary update condition is exactly

\[
d\bigl(p,T_j(\pi)\bigr)\le 1.
\tag{1}
\]

Both vectors in (1) enumerate the same three surviving exact keys in increasing order. Renumbering their mathematical ranks is not a record movement.

### Finite combinatorial theorem

There do not exist collections

\[
\{F_w:w\in\{0,1\}^4\},\qquad
\{P_v:v\in\{0,1\}^3\}
\]

satisfying all three conditions below:

1. **Coverage.** Every `F_w` and every `P_v` is nonempty.
2. **Decoding.** The `F_w` are pairwise disjoint subsets of the 24 full permutations, and the `P_v` are pairwise disjoint subsets of the 24 injective three-vectors.
3. **Two-way closure.** For every `w`, every deleted rank `j`, and the word `v` obtained by deleting bit `j` from `w`:
   - every `pi in F_w` has some `p in P_v` satisfying (1);
   - every `p in P_v` has some `pi in F_w` satisfying (1).

The two clauses in condition 3 are, respectively, deletion and insertion. The second clause is required separately for every rank gap and inserted home bit that produce `w`.

### Corollary for the representation model

No uniformly rank-equivariant inductive representation family in the stated four-slot model, over a residue universe with at least four elements, can support all legal insertions and deletions with at most one survivor relocation.

To obtain the finite theorem's hypotheses from such a family, coverage follows by inserting the keys of any desired keyset from empty. Exact decoding forbids assigning two different home words to the same visible rank layout. Uniform rank equivariance identifies the partial families used at different rank gaps and after different residue deletions, giving both directions of condition 3.

For the coupled finite model on four residue labels, a new-minimum insertion and a new-maximum insertion may use different concrete three-residue subsets. Rank coupling makes their normalized partial-layout families identical. A common concrete subset supporting every gap is not assumed.

The rest of this document proves the finite theorem. Consequently it does not depend on the particular CNF encoding, SAT solver, update implementation, or choice of canonical singleton positions.

## 2. Three elementary facts about survivor positions

For an injective three-vector `a`, write

\[
N(a)=\{p:p\text{ is injective and }d(p,a)\le1\}.
\]

It contains `a` and the three vectors obtained by moving one coordinate to the hole.

### Lemma 1: common one-move centers

For distinct injective three-vectors `a,b` over four positions:

- if `d(a,b)=1`, then `N(a) intersect N(b)={a,b}`;
- if `d(a,b)=2`, their common neighborhood contains at most one injective vector;
- if `d(a,b)=3`, their common neighborhood is empty.

Therefore at least two common injective centers imply `d(a,b)<=1`.

**Proof.** For distance one, a common center must retain the two common coordinates. There are only two remaining physical positions for the third coordinate, and they give exactly `a,b`.

For distance two, a common center must retain the common coordinate and take one of the two cross-combinations in the other coordinates. If both cross-combinations were injective, the two original differing coordinate pairs would together require four distinct physical positions besides the common coordinate: within each pair the entries are distinct, the corresponding entries differ by hypothesis, and injectivity of the cross-combinations would require the other two inequalities. Only three positions remain. Thus at least one cross-combination repeats a position, leaving at most one injective center.

Distance three is excluded by the triangle inequality. The case `a=b` has four centers and is consistent with the final implication. QED.

### Lemma 2: full layouts compatible with a middle pair

Let `a,b,c,d` be four distinct physical positions and let

\[
M=\{(a,b,d),(a,c,d)\}.
\]

The full layouts whose indicated deletion targets can each reach `M` in at most one move are exactly the following:

| Deleted ranks that must both be supported | Eligible full layouts |
|---|---|
| `1,2` | `(a,b,c,d)`, `(a,c,b,d)` |
| `2,3` | `(a,b,c,d)`, `(a,b,d,c)`, `(a,c,b,d)`, `(a,c,d,b)` |
| `0,1` | `(a,b,c,d)`, `(b,a,c,d)`, `(a,c,b,d)`, `(c,a,b,d)` |

Here the selected member of `M` may differ between the two deletions.

**Proof.** Consider deleted ranks `2,3`. If the first full coordinate were not `a`, its mismatch would consume the move for both deletions. Both surviving last coordinates would then have to be `d`, forcing two distinct full coordinates to occupy the same position. Hence the first coordinate is `a`. The second coordinate must be `b` or `c`: if it were `d`, neither target could match `M` in its last two coordinates. This leaves exactly the four listed layouts, all of which satisfy the requirement. Reversing coordinate order gives the row for deleted ranks `0,1`.

For deleted ranks `1,2`, suppose first that the first full coordinate differs from `a`. Both deletion targets must then have last coordinate `d` and their respective middle coordinates in `{b,c}`. Those two middle coordinates exhaust `b,c`, leaving the first coordinate equal to `a`, a contradiction. Thus the first coordinate is `a`; the symmetric argument forces the last coordinate to be `d`. The two middle positions can be arranged in exactly the two listed ways. QED.

This lemma gives **candidate sets**, not multiplicities. Whenever the proof concludes that both layouts in its first row are active, it separately invokes a lower bound of two for the relevant full family.

### Lemma 3: a three-equal-bit run transfers uniqueness

If `F_1000` has at least two layouts, then `P_100` has at least two layouts. The analogous statements hold after complementing homes or reversing the rank order.

**Proof.** Suppose `P_100={p}`. For any `pi=(x0,x1,x2,x3) in F_1000`, deleting the first and last zero in its final run requires `p` to be within one of

\[
(x_0,x_2,x_3),\qquad (x_0,x_1,x_2).
\]

Their only injective common center is `(x0,x1,x3)`; the other cross-combination repeats `x2`. Thus `p=(x0,x1,x3)`. This determines three coordinates of `pi`, and the unused physical position determines the fourth. There can be at most one full layout, a contradiction. QED.

## 3. Homogeneous families need at least two layouts

Fix a home bit `b` and abbreviate `F=F_bbbb`, `P=P_bbb`.

If `F={pi}` were a singleton, choose any permitted `p in P`. Inserting a new smallest residue and a new largest residue, both of home `b`, would require `p` to be within one of both

\[
T_0(\pi)=(\pi_1,\pi_2,\pi_3),\qquad
T_3(\pi)=(\pi_0,\pi_1,\pi_2).
\]

These targets differ in all three coordinates, so the triangle inequality would give `3<=2`. This is impossible. Therefore `|F|>=2`.

If `P` were a singleton, choose any `pi in F` and apply the same argument to its extreme deletions. Therefore also `|P|>=2`.

This uses the same normalized partial family for different rank contexts. That identification is supplied by the finite theorem's closure conditions, and by rank equivariance in its representation corollary.

## 4. Classify the homogeneous families with exactly two full layouts

Suppose `|F|=2`. A global permutation of the physical position labels makes one member `e=0123`. Write the other member as `sigma`. This does not permute residue ranks or change any movement count.

Any partial layout supporting gap 0 and gap 3 must use different full layouts for those two insertions: the corresponding extreme targets of one full permutation are distance three apart. In particular, deletion of rank 0 from `e` must reach a partial vector also eligible for insertion at gap 3 into `sigma`. Deletion of rank 3 from `e` has the reverse requirement. Necessary conditions are

\[
d\bigl(123,(\sigma_0,\sigma_1,\sigma_2)\bigr)\le2,
\qquad
d\bigl(012,(\sigma_1,\sigma_2,\sigma_3)\bigr)\le2.
\tag{2}
\]

Among the 23 nonidentity permutations, exactly seven satisfy (2). The complete elimination of the others can be checked from this table of the two distances:

| Distance pair | Relative permutations |
|---|---|
| `(2,2)` | `0132,0213,1023,1302,2031,3210` |
| `(1,1)` | `1032` |
| `(1,3)` | `0231,1203` |
| `(3,1)` | `0312,2013` |
| `(3,3)` | `0321,2103,2301,3120` |
| `(0,3)` | `1230` |
| `(2,3)` | `1320,2130,3201` |
| `(3,2)` | `2310,3021,3102` |
| `(3,0)` | `3012` |

For each of the seven remaining cases, examine the common centers of `T0(e)=123` and `T3(sigma)`:

| `sigma` | Injective common centers | Consequence |
|---|---|---|
| `0132` | `023` | Survives; the complete partial family is `{023,032}` |
| `0213` | `023` | Survives; the complete partial family is `{013,023}` |
| `1023` | `103` | Survives; the complete partial family is `{013,103}` |
| `1032` | `103,123` | `103` cannot insert at gap 1 into either full layout; `123` cannot insert at gap 2 |
| `1302` | `120` | Cannot insert at gap 1 into either full layout |
| `2031` | `103` | Cannot insert at gap 1 into either full layout |
| `3210` | none | The two cross-centers `121,323` repeat a physical position |

For a surviving row, the other extreme intersection supplies its second listed partial vector. Every permitted partial must serve gaps 0 and 3 using different full layouts, so it lies in one of these two extreme intersections. Both vectors are required by the extreme deletions. Hence the partial family is exactly the displayed pair; no additional partial layouts can be retained. Direct substitution checks the intermediate gaps.

Thus every two-full-layout homogeneous family is, up to physical relabeling, one of the following three **cores**, where a core means just this full/partial pair of families:

| Type | Full family | Partial family |
|---|---|---|
| Edge | `{0123,1023}` | `{013,103}` |
| Middle | `{0123,0213}` | `{013,023}` |
| Edge | `{0123,0132}` | `{023,032}` |

The two edge cases are exchanged by reversing the entire residue order and appropriately relabeling physical positions. Reversal is a symmetry of all insertion/deletion rank contexts together. Arbitrary permutations of residue ranks are not used as symmetries.

## 5. A common-center obstruction excludes every larger homogeneous family

First note a consequence of inserting the opposite home into a homogeneous partial state. If the resulting one-opposite-bit full word has a unique layout `rho`, then every `p in P` must be within one of `T_j(rho)` at the chosen gap. Consequently

\[
C(P):=\bigcap_{p\in P}N(p)\ne\varnothing.
\tag{3}
\]

We next show that a nonempty common-center set implies `|F|<=2`, using only the homogeneous full deletions.

Choose a common center and relabel physical positions so that it is `012`, with hole `3`. Then

\[
P\subseteq\{012,312,032,013\}.
\]

From any selected full permutation, delete the key occupying physical position `3`. Its survivor vector is a permutation of `0,1,2`. To be within one of the center `012`, it must already be `012`: two distinct permutations of the same occupied positions cannot differ in exactly one coordinate. To reach any of the other three displayed partial vectors, the coordinate changing to `3` consumes the move, so the other coordinates must match. The unused member of `{0,1,2}` then fixes the final coordinate and again gives survivor vector `012`.

Therefore every selected full layout inserts position `3` somewhere into `012`:

\[
F\subseteq\{3012,0312,0132,0123\}.
\]

Layout `3012` cannot delete its last-ranked key into the partial star: target `301` is at distance at least two from every member. Layout `0123` cannot delete its first-ranked key: target `123` likewise has distance at least two from every member. Hence

\[
C(P)\ne\varnothing\quad\Longrightarrow\quad
F\subseteq\{0312,0132\}\quad\Longrightarrow\quad |F|\le2.
\tag{4}
\]

Combining (3) and (4), if a homogeneous full family has at least three layouts, **each of its four one-opposite-bit full words has at least two layouts**.

For a minimal homogeneous family, the classification gives further lower bounds:

- In an edge core the two partial vectors, such as `013,103`, have no injective common center. Thus all four one-opposite-bit words need at least two layouts.
- In the middle core `P={013,023}`, the common centers are exactly `013,023`. If the opposite bit is inserted at internal gap 1 or 2, completing either center with its hole gives `0123` or `0213`, already occupied by the homogeneous word. Exact decoding forbids that completion for the mixed word. Therefore the two internal-opposite words each need at least two layouts.

Partition the 16 full home words into the five-word group around `0000`, the five-word group around `1111`, and the six balanced words with two bits of each home. The groups are disjoint. The required full-layout counts for one five-word group are:

| Homogeneous family | Group lower bound |
|---|---:|
| Two-layout middle core | `2+2+2+1+1=8` |
| Two-layout edge core | `2+4*2=10` |
| At least three homogeneous layouts | `3+4*2=11` |

If either homogeneous family were nonminimal, the total would be at least

\[
11+8+6=25>24.
\]

Decoder disjointness permits only 24 full permutations. Thus **both homogeneous full families have exactly two layouts**, and the classification applies to both. Two edge cores already require `10+10+6=26`, so they cannot coexist.

## 6. An edge core forces one more balanced layout and is impossible

Suppose there is an edge core. Complementing all homes if necessary, reversing the entire rank order for the other edge, and relabeling physical positions reduces it to

\[
F_{0000}=\{0123,1023\},\qquad
P_{000}=\{013,103\}.
\tag{5}
\]

The edge insertion bound gives `|F1000|>=2`, so Lemma 3 gives `|P100|>=2`.

Assume for contradiction that the balanced word `1100` has a unique full layout

\[
\eta=(u,v,a,b).
\]

Every `P100` layout must support insertion of a new home-1 residue at both gaps 0 and 1 into that unique full layout. The targets are `(v,a,b)` and `(u,a,b)`. Lemma 1 and the lower bound of two give

\[
P_{100}=\{(u,a,b),(v,a,b)\}.
\tag{6}
\]

Take any `pi in F1000`. Its rank-0 position must be `u` or `v`. Otherwise it occupies `a` or `b`, and its first-coordinate mismatch to both partial vectors would force the other target coordinates to equal `a,b`, contradicting injectivity. Write this first position as `c` and the other element of `{u,v}` as `t`.

For a target whose first position is `c`, the partial vector with first position `t` adds no eligible target: being within one of it would force the other two coordinates to equal `a,b`, and then the target is exactly the partial vector with first position `c`. It is therefore enough to compare with `(c,a,b)`.

Deleting the three zeros at ranks 1, 2, and 3 gives the necessary conditions

\[
\pi_2=a\ \text{or}\ \pi_3=b,\qquad
\pi_1=a\ \text{or}\ \pi_3=b,\qquad
\pi_1=a\ \text{or}\ \pi_2=b.
\]

If `pi3!=b`, the first two conditions force `pi1=pi2=a`. Thus `pi3=b`; the last condition then forces `pi1=a`, leaving `pi2=t`. Hence, using the lower bound of two again,

\[
F_{1000}=\{(u,a,v,b),(v,a,u,b)\}.
\tag{7}
\]

Deleting the unique home-1 key gives the target pair

\[
Q=\{(a,u,b),(a,v,b)\}.
\]

Every member of `Q` must be within one of `R=P000={013,103}` by deletion closure. Conversely every member of `R` must be within one of `Q` by insertion of a new smallest home-1 key. Both directions are needed.

If `b!=3`, the last-coordinate mismatch consumes the move. For a fixed `a`, at most one of the two different middle coordinates `u,v` can make the first two coordinates equal to `01` or `10`. One member of `Q` would have no deletion successor. Thus `b=3`.

If `a=0`, then `{u,v}={1,2}`, and neither member of `Q` is within one of `103`, leaving that permitted partial state without its insertion successor. If `a=1`, the same failure occurs for `013`. Therefore `a=2` and `{u,v}={0,1}`.

The presumed unique full layout is consequently

\[
\eta=(u,v,2,3)\in\{0123,1023\},
\]

already assigned to home word `0000` by (5). This decoder collision proves `|F1100|>=2`.

The edge group thus requires at least ten layouts, the other homogeneous group at least eight, and the six balanced words at least seven. Their total is at least `25>24`. This excludes every edge core.

We have proved that **both homogeneous cores are middle cores**.

## 7. A middle homogeneous core forces a nonunique alternating partial word

Normalize the home-0 middle core as

\[
F_{0000}=\{0123,0213\},\qquad
R:=P_{000}=\{013,023\}.
\tag{8}
\]

The internal-opposite insertion bound gives

\[
|F_{0100}|\ge2,\qquad |F_{0010}|\ge2.
\tag{9}
\]

Any three-vector within one of `R` must have first coordinate `0` or last coordinate `3`; otherwise those two mismatches already exceed the budget. We will use this necessary condition without asserting that it is sufficient.

Suppose `P010` were a singleton `p=(u,v,w)`, with unused position `z`. For a full `0100` layout, deletion of either of its final two zeros must reach `p`. The two deletion targets differ in one coordinate, so Lemma 1 forces

\[
F_{0100}\subseteq\{(u,v,w,z),(u,v,z,w)\}.
\]

Both are active by (9). The analogous initial-zero deletions give

\[
F_{0010}=\{(u,z,v,w),(z,u,v,w)\}.
\]

Deleting the unique home-1 record from these full layouts produces the three target vectors

\[
(u,w,z),\qquad (u,z,w),\qquad (z,u,w),
\]

each of which must be within one of `R`. If `u!=0`, the first two force `z=w=3`, impossible. Thus `u=0`. Since `z!=u`, the third vector then forces `w=3`.

This makes `p=(0,v,3)` one of `013,023`, already assigned to home word `000` by (8), rather than `010`. The collision proves

\[
|P_{010}|\ge2.
\tag{10}
\]

The same argument with the home-1 middle core, after its own physical normalization, proves

\[
|P_{101}|\ge2.
\tag{11}
\]

Its normalization need not agree with (8); only the cardinality conclusion is used together with (10).

## 8. The balanced words 0110 and 1001 must each have two layouts

Assume `F0110` has a unique layout `eta=(u,v,w,z)`. Every `P010` layout must insert a home-1 key at either internal gap 1 or 2 into it. Those target vectors are `(u,w,z)` and `(u,v,z)`. Lemma 1 and (10) therefore give

\[
P_{010}=\{(u,v,z),(u,w,z)\}.
\tag{12}
\]

Apply Lemma 2 to this middle pair. Full `0100` layouts must support deletions at ranks 2 and 3. After excluding `eta`, whose visible permutation is already assigned to `0110`, their only candidates are

\[
(u,v,z,w),\qquad (u,w,v,z),\qquad (u,w,z,v).
\tag{13}
\]

The three last coordinates in (13) are distinct. Deleting their unique home-1 key leaves first coordinate `u` and the displayed last coordinate, and must reach `R` from (8). If `u!=0`, the necessary condition from Section 7 forces the last coordinate to be `3`. At most one candidate can satisfy this, contradicting `|F0100|>=2`. Hence `u=0`.

Likewise, Lemma 2 gives the candidates for `0010`, after excluding `eta`, as

\[
(v,u,w,z),\qquad (u,w,v,z),\qquad (w,u,v,z).
\tag{14}
\]

Their first coordinates are distinct. Deleting the unique home-1 key leaves last coordinate `z`. If `z!=3`, at most one candidate can have the necessary first coordinate `0`, contradicting `|F0010|>=2`. Thus `z=3`.

The remaining positions are `{v,w}={1,2}`, so (12) becomes `P010={013,023}=P000`, a partial decoder collision. Therefore `|F0110|>=2`. Complementing homes and using the other middle core similarly proves `|F1001|>=2`.

## 9. The 24 full permutations are now exactly exhausted

The following eight full home words each need at least two layouts:

\[
0000,\ 1111,\ 0100,\ 0010,\ 1011,\ 1101,\ 0110,\ 1001.
\]

The first two are homogeneous, the next four are internal-opposite words of the two middle cores, and the final two were proved in Section 8. The other eight home words each need at least one by coverage.

Therefore the number of distinct full visible layouts is at least

\[
8\cdot2+8\cdot1=24.
\]

There are only 24 available permutations and the families are disjoint. Every displayed lower bound is consequently attained exactly. In particular, the alternating full home words are both unique:

\[
F_{0101}=\{A\},\qquad F_{1010}=\{B\}.
\tag{15}
\]

This is a derived uniqueness statement, not a restriction imposed on the candidate family.

## 10. The two unique alternating full layouts force a terminal collision

Every `P010` layout must insert a home-1 key at gap 0 into `B`, and at gap 3 into `A`. Thus it is a common one-move center of `T0(B)` and `T3(A)`. By (10), there are at least two such centers. Lemma 1 gives

\[
d\bigl(T_0(B),T_3(A)\bigr)\le1.
\tag{16}
\]

Similarly, the two-or-more layouts of `P101` insert a home-0 key at gap 0 into `A` and at gap 3 into `B`, giving

\[
d\bigl(T_0(A),T_3(B)\bigr)\le1.
\tag{17}
\]

For this local calculation relabel physical positions to make `A=0123`. Equations (16) and (17) say that the suffix of `B` agrees with `012` in at least two places, and the prefix of `B` agrees with `123` in at least two places.

If `B0!=1`, its prefix requirement forces `B1=2,B2=3`, leaving at most one possible suffix match; thus `B0=1`. If `B3!=2`, the suffix requirement forces `B1=0,B2=1`, leaving at most one prefix match; thus `B3=2`. Distinctness and the prefix requirement then give `B2=3,B1=0`. Therefore `B=1032`.

Restoring arbitrary physical names, write

\[
A=(s,x,t,y),\qquad B=(x,s,y,t).
\]

The two target vectors for `P010` are `(s,x,t)` and `(s,y,t)`. They differ in one coordinate, so Lemma 1 and (10) force

\[
P_{010}=M:=\{(s,x,t),(s,y,t)\}.
\tag{18}
\]

Deleting either middle home-1 key of a full `0110` layout must reach `M`. The first row of Lemma 2 gives

\[
F_{0110}\subseteq\{(s,x,y,t),(s,y,x,t)\}.
\]

Section 8 separately proved `|F0110|>=2`, so **both** of these permutations are active and already assigned to home word `0110`.

A full `0100` layout must delete its final two zeros into `M`. The second row of Lemma 2 leaves only four candidates:

\[
(s,x,y,t),\quad (s,x,t,y),\quad
(s,y,x,t),\quad (s,y,t,x).
\]

The first and third are already occupied by `0110`. The second is exactly `A`, already occupied by `0101` in (15). Exact decoding therefore leaves at most the fourth candidate for `F0100`.

This contradicts its independently established lower bound `|F0100|>=2`. The finite theorem, and hence the rank-equivariant representation corollary, are proved. QED.

## 11. What was proved, and what verification supports it

The proof is a finite mathematical obstruction. It uses only all-distinct-residue states of occupancy three and four, coverage, decoder uniqueness, and the two directions of one-survivor-move closure. Duplicated residues and states of occupancy at most two are not needed after coverage has been established. Adding their obligations cannot remove this contradiction.

For the storage representation application, the hypothesis that makes these local families coherent across actual residue subsets is uniform rank equivariance. This document alone does not prove a lower bound for an arbitrary finite-alphabet numeric-residue-dependent decoder, and does not identify a threshold for a finite machine-word universe. Any extension beyond the stated hypothesis needs a separate argument.

The result is not an engine benchmark, does not establish a performance improvement, and makes no claim that the general combinatorial methods or known inequalities used in the wider research program are new. Its contribution here is a complete exclusion of the specified candidate representation model.

### Verification and provenance

The analytic dependencies are all included above. The following independent or reproducible finite audits support its small-coordinate facts:

- `homogeneous_core_audit.rs` and `homogeneous-core-results.json`: all 23 relative second full permutations, all 24 injective partial vectors, and every gap in the two-full homogeneous classification; three feasible adjacent-transposition cores and seven cases passing the necessary extreme tests.
- `rank-star-independent.rs` and `rank-star-independent-results.json`: an independent exact-survivor-position audit, including 2,304 partial/full/gap eligibility checks and 1,104 pair/gap intersection checks, reproducing the classification.
- `three_full_center_audit.rs` and `three-full-center-results.json`: an independently written small star-neighborhood check. Section 5 supplies a shorter general analytic argument and does not depend on this enumeration.
- `EDGE_CORE_ELIMINATION_REVIEW.md`: separate independent review of the edge-case proof, including the need for both directions of partial/full closure and the permissible order-reversal symmetry.
- `final_rank_collision_audit.rs` and `final-rank-collision-results.json`: independent enumeration of all 576 pairs of full permutations, verifying the 24 possible alternating pairs and the terminal candidate-set collision.

The Rust audit programs use the verified Rust 1.100.0 toolchain, Edition 2024, safe standard-library code, and no SAT search. These bounded geometric audits are not performance measurements and are not a kernel-checked formalization of the complete theorem.

The previously frozen SAT experiments reached resource limits without a verdict. Their native proof fragments are not presented as UNSAT certificates. The separate RUP certificates for redundant clauses establish only those clauses' redundancy. Neither those clauses nor their certificate status is a premise of this analytic proof.

Complete-chain independent reviews and any later formalization are to be recorded as separate artifacts, bound to the exact hash of this document, rather than inferred from the fact that local finite audits passed.
