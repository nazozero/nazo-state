# Independent review: complete middle-core case normalization

Date: 2026-11-29 UTC. Scope: exact finite permutation geometry and whole-family symmetries in the four-slot, one-survivor-relocation rank-equivariant model. No SAT solver, branch CNF implementation or tracked-file edit was performed.

## Current disposition

The homogeneous exact-two and edge-exclusion theorems reduce every feasible full model to two middle-type cores. The normalization below reduces the eleven concrete relative core choices to **four explicit representatives**. This is a complete case-covering statement, not a feasibility or impossibility result for any branch.

The research lead subsequently moved to independent review of a proposed direct obstruction for every middle+middle configuration. The case evidence is preserved as an intermediate; no branch solve or subsystem implementation is active or authorized by this report.

## Definitions and prerequisites

A full permutation `pi=(pi0,pi1,pi2,pi3)` maps **sorted residue ranks to physical positions**. A three-record vector uses the same convention. Composition is `(a o b)[i]=a[b[i]]`; physical-position relabeling acts on the left, and reversing full residue order acts on the right by `r=(3,2,1,0)`.

The reviewed prerequisites are:

- `homogeneous-layout-analysis.md`: classification of a two-layout homogeneous family into adjacent-rank-transposition cores and its forced two-element partial family.
- `homogeneous-common-center-obstruction.md`: every feasible homogeneous full family has exactly two layouts.
- `edge-core-obstruction.md`: an edge core forces a balanced-word multiplicity and would require at least 25 full visible layouts; hence both surviving cores are middle type.

The new edge argument was read in full for scope and normalization. Its use of global home complement, order duality and physical-position relabeling is compatible with this case reduction. The present report does not treat the earlier note's now-superseded open nonminimal/edge cases as still active.

Let `e=0123`, `b=0213` (the adjacent rank transposition `(12)`), and `H={e,b}`. Any middle homogeneous full family is a pair `sigma H={sigma,sigma o b}`. Its forced partial family is the corresponding physical image of `{013,023}`.

## Eleven raw middle+middle cases

Choose either member `pi` of the home-0 full family and globally relabel physical positions by `pi^-1`. This makes

`F0={0123,0213}` and `P0={013,023}`.

The twelve pairs `sigma H` partition `S4` into two-element cosets. Decoder uniqueness forbids sharing a full visible permutation between home words `0000` and `1111`. Since two cosets are either equal or disjoint, `F1` can be any of the other eleven cosets, and no others.

The choice of which original `pi` is mapped to identity produces a residual physical swap `(12)`. It is a symmetry, not an extra model restriction.

The earlier singleton canonical units must be removed from this normalization. Fixing a full permutation uses the physical relabeling freedom; retaining unrelated singleton-position requirements without a joint orbit-covering proof would be unsound. Neither the enumeration nor the branch definitions here includes those units.

## Four representatives

Every row below uses the common `F0` and `P0` displayed above.

| Representative | Home-1 full family `F1` | Home-1 partial family `P1` |
| --- | --- | --- |
| A (MM-01) | `{0132,0312}` | `{012,032}` |
| B (MM-04) | `{1032,1302}` | `{102,132}` |
| C (MM-05) | `{1230,1320}` | `{120,130}` |
| D (MM-11) | `{3120,3210}` | `{310,320}` |

Only two commuting involutions are needed to cover these four orbits:

- `S`: swap physical position labels 1 and 2, leaving ranks and home bits unchanged.
- `T`: reverse residue order and then replace every physical position `x` by `3-x`.

For a full or all-distinct partial position vector, `T` reverses the coordinate order and applies physical map `3210` componentwise. Both transformations preserve the fixed home-0 full and partial families as sets. Their four-element generated subgroup has orbit sizes **4,2,4,1** on the eleven choices. Global home complement is a valid symmetry but is not needed for this remaining quotient; checking the larger 96-element physical/home/order group produced no additional mergers.

### Why order reversal is valid for the whole model

For arbitrary normalized states, including doubled residues, reverse the order of the **distinct residue ranks** while preserving each home bit and exact payload identity. Do not reverse an exact-key list in a way that would exchange the two homes of a repeated residue. Define the transformation on the before/request union alphabet; the induced normalizations of before and after are compatible with the reflected insertion gap or deletion rank.

Equivalently, a uniform representation family can be applied to the opposite ordering of the same residue universe, followed by a fixed physical permutation. This does not require an order-reversing automorphism of every particular universe. Equality/inequality of survivor positions and hence relocation counts are unchanged.

These transformations map complete families and policies to other feasible families. They do **not** require selected membership to equal the membership of its image. No symmetry-invariance constraints such as `A_s=A_g(s)` have been assumed.

## Explicit transforms for every raw case

`g` below gives the image of physical labels `0,1,2,3`. Apply rank reversal first when indicated, then `g` componentwise; no row needs home complementation. All full **and partial** tuples were checked against the target representative.

| Raw case | Its `F1` | Representative | Physical map `g` | Reverse ranks? |
| --- | --- | --- | --- | --- |
| MM-01 | `{0132,0312}` | A | `0123` | No |
| MM-02 | `{0231,0321}` | A | `0213` | No |
| MM-03 | `{1023,1203}` | A | `3210` | Yes |
| MM-04 | `{1032,1302}` | B | `0123` | No |
| MM-05 | `{1230,1320}` | C | `0123` | No |
| MM-06 | `{2013,2103}` | A | `3120` | Yes |
| MM-07 | `{2031,2301}` | B | `0213` | No |
| MM-08 | `{2130,2310}` | C | `0213` | No |
| MM-09 | `{3012,3102}` | C | `3210` | Yes |
| MM-10 | `{3021,3201}` | C | `3120` | Yes |
| MM-11 | `{3120,3210}` | D | `0123` | No |

This table is a constructive coverage certificate. The script also enumerates all 96 combinations of physical permutation, global home complement and order reversal to verify the exact four-orbit count. Representative selection is an existence-preserving symmetry reduction, not a RUP consequence of the unrestricted formula.

## Partial decoder conflicts do not remove further raw cases

The forced homogeneous partial pairs are disjoint for every one of the eleven raw MM cases. This was independently checked through the maximal-partial predicate

`Pmax(F)= {p: for every j, some f in F satisfies d_H(p,T_j(f))<=1}`

and through the inverse full-deletion obligations.

There is also a simple reason. A middle partial pair fixes its first and last physical coordinates and uses the other two positions as its alternative middle coordinates. If its partial pair shares a vector with `{013,023}`, those fixed outer positions must be `0,3`; its full coset is then exactly `H`, already excluded by full decoder uniqueness. Thus the eleven-to-four reduction does not silently drop a difficult case through an unsupported partial-conflict test.

## Preserved earlier 21-case intermediate

Before edge exclusion, the complete raw count was 11 middle+middle cases plus 10 edge+middle cases. For the latter, global home complement orients the edge core to home 0, order reversal makes it the `(01)` edge, and physical normalization makes `F0={e,(01)}`. These two full permutations lie in two different middle cosets; excluding those two of twelve leaves ten.

The independent enumeration checked all **612** ordered, disjoint, unfixed homogeneous core configurations admitted by that earlier theorem: 132 middle+middle and 480 edge+middle including both orientations. Every one mapped to one of the 21 raw cases, with an explicit physical/home/order transform. The subsequent edge theorem removes the ten edge+middle branches; their records remain historical evidence and must not be mistaken for current unresolved cases.

## Conditional composition with a necessary two-layer subsystem

If branch computation were ever needed, a sound necessary subsystem would keep the all-distinct full states and all-distinct three-record states, their decoder exclusions, coverage of all sixteen full and eight partial home words, and every full-to-partial deletion and fresh-residue partial-to-full insertion. It has `16*24 + 8*24 = 576` possible state variables. Eligibility is exactly Hamming distance at most one between a partial vector and the full vector with the inserted/deleted rank removed.

Any complete rank-equivariant solution restricts to a solution of this subsystem: all retained operations stay within the two layers. Dropping smaller occupancies and doubled-residue operations weakens the constraints. A positive subsystem assignment would therefore be only a necessary-case witness, not a complete storage construction. Conversely, checked infeasibility of all four branches, combined with the prerequisite theorems and this explicit symmetry coverage, would exclude the full rank model.

The branch units are not individually implied by the unbranched formula. Their correct justification is the exhaustive disjunction of symmetry-normalized cases. Model metadata would need to distinguish this necessary subsystem, its branch, the full-layout normalization, and the absence of the previous singleton units. No such CNF or solve was created in this work.

## Reproducibility and status

- `verify_core_case_split.py`, `case-split-results.json`, `all-core-normalizations.json`: preserved 21-case intermediate and explicit normalization of all 612 earlier configurations.
- `verify_middle_orbits.py`, `middle-orbit-transforms.json`: current eleven middle cosets, four exact representatives, all explicit tuple transformations and theorem-note identity.

The finite checks use direct permutations and Hamming comparisons only. They neither call a SAT solver nor assert that any branch extends to a complete model. The mathematical reviewer independently confirmed the whole-family WLOG interpretation of the transformations.
