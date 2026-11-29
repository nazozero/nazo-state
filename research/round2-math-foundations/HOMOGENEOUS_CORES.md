# Tight homogeneous cores and their consequences for mixed home words

Date: 2026-11-29 UTC. New reasoning kept separate from the frozen 145-cut experiment. No tracked repository or frozen proof artifact was altered. No SAT solver was used.

## Results so far

For the four-slot, one-survivor-relocation, rank-equivariant model:

1. The homogeneous lower bounds of two full and two three-record layouts are locally attainable.
2. If a homogeneous full home word has exactly two permitted layouts, its complete homogeneous three-record family has exactly two layouts. Up to a global permutation of physical positions, only three such cores exist, corresponding to an adjacent transposition of the full residue ranks.
3. An edge-adjacent core forces all four full home words with one opposite bit to have at least two layouts. A middle-adjacent core forces this for the two internal opposite-bit words.
4. These implications give an **unconditional lower bound of 20 full layouts** in the all-distinct-residue class. If both homogeneous full words attain their two-layout minimum, the bound is 22 for two middle cores, 24 for one edge and one middle core, and 26 for two edge cores. The last case is impossible because only 24 full visible permutations exist.

The unconditional claim does not assume that either homogeneous family is minimal. No impossibility of the complete model follows yet.

## 1. The homogeneous full/partial subsystem

Fix one home bit `b`. Let `F` be the permitted full permutations for home word `bbbb`, and `P` the permitted three-record position vectors for word `bbb`. All residues in this section are distinct and are indexed by increasing rank.

A full permutation `pi=(pi0,pi1,pi2,pi3)` maps residue rank to physical position. A partial vector has three distinct physical positions. Define

\[
T_j(\pi)=(\pi_0,\ldots,\pi_{j-1},\pi_{j+1},\ldots,\pi_3).
\]

Deletion of rank `j`, or insertion of a new rank-`j` residue in the reverse direction, is eligible exactly when

\[
\operatorname{dist}_H(p,T_j(\pi))\le1.
\]

These are positions of the old surviving exact identities, not comparisons of after-state normalized key numbers. Rank-equivariant membership is what makes all four rank-gap insertion contexts apply to the same partial vector.

Every permitted `pi` must have an eligible `p` for each `j`; every permitted `p` must have an eligible `pi` for each `j`. These requirements are necessary in the complete model and form the subsystem analyzed here. Opposite-home insertions and lower-occupancy operations are initially omitted.

## 2. A locally tight explicit construction

Take

\[
F=\{0123,0213\},\qquad P=\{023,013\},
\]

where strings denote the corresponding position tuples. The following table supplies a policy; the number in parentheses is the number of relocated survivors.

| Source | Gap/deleted rank 0 | 1 | 2 | 3 |
|---|---|---|---|---|
| Full 0123, delete | 023 (1) | 023 (0) | 013 (0) | 013 (1) |
| Full 0213, delete | 013 (1) | 013 (0) | 023 (0) | 023 (1) |
| Partial 023, insert same home | 0123 (1) | 0123 (0) | 0213 (0) | 0213 (1) |
| Partial 013, insert same home | 0213 (1) | 0213 (0) | 0123 (0) | 0123 (1) |

Thus both two-layout lower bounds are tight in this homogeneous subsystem.

The two home values can even have disjoint homogeneous cores: use the displayed core for home 0, and reverse all four physical position labels for home 1. Its full layouts are `{3210,3120}` and its partial layouts are `{310,320}`. There is no visible-projection conflict between those two cores. This does not satisfy or analyze their mixed-home update obligations; it demonstrates why homogeneous coverage and decoder uniqueness alone cannot improve the local lower bounds.

## 3. Classification when exactly two homogeneous full layouts are allowed

Choose one full layout and apply a global physical-position permutation that makes it `0123`. This does not change residue ranks or any movement count. Write the other full layout as `sigma`.

For these two full layouts, any permitted partial vector must belong to

\[
P_{\max}=\bigcap_{j=0}^{3}
\{p:\operatorname{dist}_H(p,T_j(e))\le1
\ \text{or}\ \operatorname{dist}_H(p,T_j(\sigma))\le1\}.
\]

This is the maximal partial family that can insert at every rank gap into the chosen full family. One must additionally check that every full deletion can reach some member of it. If this fails for the maximal family, no smaller choice works.

### Reduction to seven relative permutations

The vectors `T0(pi)` and `T3(pi)` differ in all three coordinates for any permutation `pi`; no partial vector can be within one of both. Therefore a partial used to delete rank 0 from `e` must use `sigma` to support insertion at gap 3. Likewise a partial used to delete rank 3 from `e` must use `sigma` for insertion at gap 0.

Necessary conditions are consequently

\[
\operatorname{dist}_H((1,2,3),(\sigma_0,\sigma_1,\sigma_2))\le2,
\]

\[
\operatorname{dist}_H((0,1,2),(\sigma_1,\sigma_2,\sigma_3))\le2.
\]

Equivalently, `sigma` has at least one `sigma_i=i+1` and at least one `sigma_j=j-1`. Among the 23 nonidentity permutations of four elements, exactly the seven rows below satisfy these conditions. This can be checked directly by the six transpositions, three double transpositions, eight 3-cycles, and six 4-cycles; the accompanying Rust program also checks all 23 explicitly.

| sigma | Partial candidates serving deletion 0 from e and insertion 3 into sigma | Outcome |
|---|---|---|
| 0132 | 023 | Survives; complete partial family `{023,032}` |
| 0213 | 023 | Survives; complete partial family `{013,023}` |
| 1023 | 103 | Survives; complete partial family `{013,103}` |
| 1032 | 103 or 123 | 103 cannot insert at gap 1; 123 cannot insert at gap 2 |
| 1302 | 120 | Cannot insert at gap 1 into either full layout |
| 2031 | 103 | Cannot insert at gap 1 into either full layout |
| 3210 | None injective | The two possible radius-one centers repeat a physical position |

For example, the last row requires an injective common radius-one center of `123` and `321`. Its only cross-combinations are `121` and `323`, both invalid. For row `1032`, candidate `103` has distance two from both gap-1 targets, while candidate `123` has distance two from both gap-2 targets. The other failed rows are checked in the same table directly.

For each surviving row, the analogous extreme-gap intersection on the other side is a single partial vector. Any permitted partial must cover gap 0 and gap 3 using different full layouts, so it lies in one of those two extreme intersections. Hence there are no additional permitted partial vectors. Both listed vectors are required by the extreme deletions, and they satisfy all intermediate obligations.

The complete classification is therefore:

| Relative adjacent transposition | Full family | Forced partial family | Type |
|---|---|---|---|
| (01) | `{0123,1023}` | `{013,103}` | Edge |
| (12) | `{0123,0213}` | `{013,023}` | Middle |
| (23) | `{0123,0132}` | `{023,032}` | Edge |

This classification allows arbitrary other home words elsewhere in the representation family. It constrains a homogeneous word only when that word has exactly two full layouts.

## 4. Opposite-home insertions expose additional multiplicities

Fix one of the minimal homogeneous cores and insert a new residue with home `1-b` at a fixed rank gap. The resulting full home word has one opposite bit. If that word had a unique full layout `rho`, its old-record position vector `T_j(rho)` would have to be an injective common radius-one center of both permitted homogeneous partial vectors.

### Edge cores

Their two partial vectors exchange two coordinates, e.g. `013` and `103`. The only radius-one cross-centers repeat a position. Thus no injective center exists, independently of the insertion gap.

Consequently **each of the four one-opposite-bit full words needs at least two layouts** when its source homogeneous family is an edge core.

### Middle core

Its partial vectors are `013` and `023`. Their injective common radius-one centers are exactly these same two vectors. If the opposite bit is inserted at gap 1 or gap 2, inserting the unused position into either center yields one of the already active full layouts `0123` or `0213`.

Those visible permutations already decode as homogeneous home word `bbbb`; assigning one of them to the mixed home word would be a decoder collision. Therefore the two internally placed opposite-bit words each require at least two layouts.

For gap 0 or gap 3, the common-center completions do not all collide with the homogeneous core, so this argument alone does not force multiplicity for the two external opposite-bit words.

These statements are independent of actual numeric residue values because the compared insertions use rank-equivariant membership. They are not deductions for an unrestricted finite alphabet without that coupling.

## 5. Global full-layout count consequences

There are 16 full all-distinct-residue home words and only 24 full visible position permutations. Decoder uniqueness makes their layout sets pairwise disjoint.

Partition ten of the home words into two five-word groups: a homogeneous word and the four words containing exactly one opposite bit. The two groups are disjoint; the remaining six words have two bits of each home.

For either five-word group:

- If its homogeneous word has at least three layouts, the group has at least seven layouts by coverage of the other four words.
- If it has exactly two layouts, the classification applies. A middle core forces at least eight layouts in the group, and an edge core forces at least ten.

Therefore each group has at least seven layouts in all cases. The six remaining words need at least one each, giving the unconditional bound

\[
\boxed{\text{at least }7+7+6=20\text{ full layouts}.}
\]

If both homogeneous words attain their two-layout minimum, stronger conditional counts follow:

| Homogeneous core types | Full-layout lower bound |
|---|---:|
| Middle + middle | 8 + 8 + 6 = 22 |
| Edge + middle | 10 + 8 + 6 = 24 |
| Edge + edge | 10 + 10 + 6 = 26; impossible |

In the edge-plus-middle case, feasibility would require every one of the 24 full permutations to be used and every lower bound in that row to be attained exactly. In particular, the edge-side four opposite words and middle-side two internal opposite words would each have exactly two layouts, while the middle-side two external opposite words and all six balanced words would be unique. This is a sharply constrained case for further analysis, not yet a contradiction.

When either homogeneous word uses more than two layouts, the adjacent-core classification does not apply to that word. Such cases remain explicitly open and cannot be dismissed to promote the conditional 22/24 bounds to a larger unconditional lower bound.

## 6. Reproducible bounded verification and provenance

- `homogeneous_core_audit.rs`: standalone safe Rust 1.100.0 / Edition 2024 program, standard library only.
- `homogeneous-core-results.json`: direct output preserving all 23 relative-permutation cases, their maximal partial families, missing deletion obligations, and candidate unique opposite-home completions.

The program fixes the first full permutation by physical symmetry, examines the remaining 23, and checks all 24 possible injective partial vectors and all four gap constraints. This is a fixed finite table audit, not another SAT run or a search of the complete representation model. It also verifies the opposite-home common-center conclusions for each surviving core.

Compilation and execution both returned exit status 0 using:

```sh
/home/agent/.cargo/bin/rustc +1.100.0 --edition=2024 -O homogeneous_core_audit.rs -o homogeneous_core_audit
./homogeneous_core_audit > homogeneous-core-results.json
```

Exactly seven relative permutations passed the necessary extreme conditions; exactly three admitted a closed two-full-layout homogeneous core. Every accepted case has exactly two admissible partial vectors. No timings are interpreted as hardware performance.

The result is a local structural theorem and a set of explicit finite counterexamples to stronger homogeneous-only lower bounds. No priority claim for these combinatorial observations or new storage algorithm is made.

## 7. Exact missing step

The homogeneous constraints alone are now exhausted at their two-layout minimum: explicit cores attain it. To obtain a complete obstruction, one must prove that the mixed-home obligations, duplicated residues, or lower-occupancy obligations cannot coexist with the remaining layout budgets, including the nonminimal homogeneous cases.

The most immediate rigid subcase is one edge core plus one middle core, where all 24 full permutations would be consumed. It remains to derive an unavoidable collision or construct its compatible mixed families. No such conclusion has been assumed in this note.
