# Implied coverage and multiplicity cuts; limits of the current obstruction

Date: 2026-11-29 UTC. Independent mathematical analysis of redundant constraints for the finite and rank-equivariant origin models. No solver, heavy search, or engine modification was performed for these deductions. This note assumes no UNSAT conclusion.

## Verdict

The following cuts are logically implied by the base models:

1. **Coverage of every logical keyset:** valid in the ordinary finite model and in its rank quotient, including sets containing both homes of a residue.
2. **At least two layouts for each homogeneous full normalized home word when `m>2d+1`:** valid in the rank-equivariant model. In the current `m=4,d=1` case, the affected home words are `0000` and `1111`.
3. **At least two layouts for each homogeneous normalized partial word of occupancy `m-1` under the same guard:** also valid in the rank-equivariant model. Here the words are `000` and `111`.

Adding these constraints does not change the satisfying representation families. A negative certificate for the augmented formula can therefore establish the same restricted mathematical negative result, provided its proof is bound to the augmented formula and the implication proofs here are retained. A proof of an arbitrary strengthened formula without those implications would not suffice.

The proposed observation about a unique `0001` full layout is also correct. It forces a unique `001` partial layout, and the converse holds. Several additional conditional constraints and a dual partial-layout multiplicity follow, but none currently yields a contradiction with the 24 available full permutations. The full rank model remains unresolved by this analysis.

## 1. Finite logical-keyset coverage

Let `A` be a selected representation set satisfying the base empty-state and insert/delete closure constraints. Let `K` be any set of distinct exact keys with `|K|<=m`. Choose an ordering `k1,...,kn` of its keys.

Starting from the selected empty array, insert `k1`, then `k2`, and so on. At step `i`, the key is absent and the occupancy is `i-1<m`, so insertion is legal. Closure supplies a selected successor having exactly the previous keyset plus that key. Induction therefore reaches a selected representation of `K`.

Consequently the base formula implies

\[
\bigvee_{s:\,keys(s)=K} A_s.
\]

The proof requires no assumptions about insertion order, unique representation of a keyset, position canonicalization, or accessibility of every selected array. It constructs one reachable representation of each requested set. The two homes of one residue are distinct exact keys, so the same insertion argument covers duplicated-residue keysets.

For `m=4,u=4`, the number of ordinary finite keysets of size at most capacity is

\[
\sum_{k=0}^{4}\binom8k=163.
\]

The empty-keyset coverage clause is already the existing empty-state requirement; appending it again is redundant and harmless.

## 2. Coverage in the normalized rank quotient

A normalized logical keyset uses consecutive ranks `0,...,r-1`, with each rank occurring with home subset `{0}`, `{1}`, or `{0,1}`. Its occupancy, counting exact keys, is at most `m`.

Every such keyset is an actual finite keyset over the alphabet `[m]`. Apply the preceding insertion induction to that canonical finite representative and then substitute normalized state variables. This yields

\[
\bigvee_{z:\,keys(z)=K_{\mathrm{norm}}} Z_z
\]

for every normalized keyset. Equivalently, coverage of any increasing embedding of this keyset produces exactly this same normalized clause: arrangement of the exact keys and increasing relabeling commute.

This does not replace the need for all original concrete transition clauses. Coverage says that a representation exists, while closure says that every permitted state can respond to every legal operation. Both remain necessary.

### Exact count of normalized coverage clauses

Let `a_k` be the number of normalized logical keysets of occupancy `k`. Reading the used ranks in increasing order, each rank contributes either one exact key in one of two home choices, or both homes. Therefore

\[
a_0=1,\quad a_1=2,\qquad a_k=2a_{k-1}+a_{k-2}.
\]

At occupancies `0,1,2,3,4`, the counts are `1,2,5,12,29`. Thus the four-slot quotient has **49** distinct normalized logical keysets and 49 corresponding coverage ORs if the empty one is included.

## 3. Homogeneous full-layout multiplicity

The general proof is in `RANK_MODEL.md` (layout-multiplicity section). The particular cut used here follows directly as follows.

Fix a home bit `b` and a selected normalized partial state with `m-1` distinct residues, all of home `b`. Such a state exists by coverage. Let its old-record position vector be `p` in increasing residue order.

Insert a new smallest residue of home `b`, and separately a new largest residue of home `b`. Both must be supported by the rank-equivariant family. If the full homogeneous home word had only one permitted position permutation `pi`, the target vectors of the surviving old records would be

\[
v_0=(\pi(1),\ldots,\pi(m-1)),\qquad
v_{m-1}=(\pi(0),\ldots,\pi(m-2)).
\]

They differ in all `m-1` coordinates. Each must differ from `p` in at most `d` coordinates, so Hamming distance would imply `m-1<=2d`. If `m>2d+1`, this is impossible. At least two full permutations are therefore required for each value of `b`.

### Why this proof is rank-specific

In finite alphabet `[m]`, there need not be one concrete partial state with room for both an additional smaller and an additional larger residue. Use two embeddings of the same normalized partial shape: labels `1,...,m-1` for insertion of label `0`, and labels `0,...,m-2` for insertion of label `m-1`. Rank membership coupling requires the same physical partial arrangement in both embeddings. Without that coupling the two partial layouts may differ, and the proof does not establish this cut for the unrestricted finite model.

For `m=4,d=1`, this is an at-least-two requirement on the 24 full permutations of keyset `{0,2,4,6}` and separately of `{1,3,5,7}` in exact-key encoding `2*rank+home`.

## 4. Exact Boolean form of the multiplicity cuts

For a full homogeneous keyset, let `x1,...,xN` be its layout variables, where `N=m!`. The family of clauses

\[
\bigvee_{j\ne i}x_j\qquad(i=1,\ldots,N)
\]

is equivalent to selecting at least two variables when `N>=2`:

- With no selected variable, every clause is false.
- With exactly one selected variable `x_i`, the clause omitting it is false.
- With at least two selected variables, every clause contains a selected one.

For full homogeneous words, the current four-slot rank model therefore adds `2*24=48` OR-except-one clauses. The dual partial-word theorem below supplies two more groups of `4! = 24` layouts, hence another 48 clauses. Together with all normalized coverage clauses, the finalized augmentation adds **145 clauses**, including the duplicate empty coverage clause. No auxiliary variables or restrictions on which layouts are chosen are required.

The initial proposal contained only the first 97 clauses. The dual partial-word result was added before the first cut-model experiment; that 97-clause preflight is superseded by the explicitly identified 145-clause variant. No additional conditional cuts from the later sections are included.

If the guard `m>2d+1` does not hold, this particular two-layout theorem supplies no cut. The broader run bound may provide other information, but is not being silently added to this experiment.

## 5. The unique-run-three observation is correct

Consider full home word `0001` at four distinct residue ranks. Suppose it has exactly one permitted full permutation

\[
\pi=(a_0,a_1,a_2,a_3),
\]

with all positions distinct. Every permitted partial state with home word `001` must support inserting a new home-0 residue at gaps 0, 1, and 2. The three target vectors for its old records are

\[
T_0=(a_1,a_2,a_3),\quad
T_1=(a_0,a_2,a_3),\quad
T_2=(a_0,a_1,a_3).
\]

The partial vector `p` must be injective and at Hamming distance at most one from every `T_i`.

The extreme vectors `T0,T2` differ at their first two coordinates. A radius-one center must therefore agree with their common third coordinate and choose one of the two cross-combinations in the first coordinates. These are

\[
(a_1,a_1,a_3)\quad\text{or}\quad(a_0,a_2,a_3).
\]

The first is not injective. The second is exactly `T1` and is within one of all three targets. Therefore

\[
\boxed{p=(\pi(0),\pi(2),\pi(3))}
\]

is the only permitted partial layout. Coverage ensures that it exists.

### Converse and symmetric cases

If the partial home word `001` has only one permitted layout `p`, each selected full `0001` permutation must support all three deletions from its zero run into that same `p`. The same center argument forces `p=(pi0,pi2,pi3)`. The one unused physical position determines `pi1`, so there is only one such full permutation. Coverage again ensures existence.

Consequently uniqueness is equivalent for these full/partial pairs:

| Full home word | Partial word | Forced partial vector if unique |
|---|---|---|
| 0001 | 001 | `(pi0,pi2,pi3)` |
| 1110 | 110 | `(pi0,pi2,pi3)` |
| 1000 | 100 | `(pi0,pi1,pi3)` |
| 0111 | 011 | `(pi0,pi1,pi3)` |

This is conditional structure, not evidence that those words must have unique representations. Adding a uniqueness assumption would incorrectly strengthen the model.

## 6. Further deductions that do not yet give an obstruction

### A dual multiplicity bound for partial states

Fix any selected full permutation `pi` with a home run of length `L`. Deleting any rank in that run produces the same partial home word. The corresponding old-record target vectors have pairwise Hamming distance equal to the difference between deletion indices.

One fixed permitted partial layout can be within `d` position changes of at most `2d+1` of these deletion vectors, by the same diameter argument as for full layouts. Therefore the partial word also needs at least `ceil(L/(2d+1))` permitted layouts.

In particular, with a homogeneous full word `L=m`, the guard `m>2d+1` implies that its homogeneous partial word of occupancy `m-1` has at least two layouts. Each such partial keyset has `m!` layouts: place its `m-1` distinct exact keys and the one empty position. This is the dual multiplicity cut included in the finalized augmentation.

At `m=4,d=1`, the partial words `000` and `111` each need at least two layouts, because the full words `0000` and `1111` exist. This raises the minimum number of selected all-distinct three-record layouts from 8 to 10, still below their 24 available visible arrays.

### Constraints when two partial words are unique

Suppose `001` and `011` have unique layouts

\[
p_{001}=(a,b,c),\qquad p_{011}=(d,e,f).
\]

Any selected full `0011` layout must support deleting either initial zero into `p011`, and either final one into `p001`. The first pair fixes its last two positions to `(e,f)`; the second fixes its first two positions to `(a,b)`. Hence its only possible full permutation is `(a,b,e,f)`.

Coverage makes that permutation mandatory, so the pairs `{a,b}` and `{e,f}` must be disjoint, and `0011` is unique. Moreover `c` is either `e` or `f`, and `d` is either `a` or `b`. The analogous statement holds for unique `100` and `110`, forcing a unique `1100` full layout.

If the run-three full words `0001` and `0111` are also unique, one of the four combinations just described is excluded by a decoder collision: when `c=f` and `d=a`, their forced full permutations both become `(a,e,b,f)` although their home words differ. The other combinations have not been ruled out by this reasoning.

These implications may help explain a future proof or witness, but they do not establish an additional mandatory full-layout count beyond 18. They can force positions or uniqueness under stated premises; those premises themselves need not hold because extra full and partial representations are allowed.

## 7. What remains unresolved

The proved full-layer lower bound is still 18 selected permutations against 24 available, leaving room for six additional representations beyond the two already required for homogeneous words. The dual partial bound and the conditional run-three relations do not presently eliminate that room.

No contradiction exceeding 24 full layouts was derived. No complete representation family was constructed. The ordinary finite model, the rank-equivariant model, and the redundantly strengthened rank formula must retain their distinct proof scopes. The cuts provide explicit consequences for propagation and proof interpretation; whether they improve a bounded solver run is an experimental question, not a mathematical performance promise.


## 8. Frozen CP11 experiment and recovery

The exact final variant is `rank_coverage_full_partial_multiplicity_v1`.
Read `RANK_CUTS_REVIEW.md`, `reviews/rank-cuts/READY_MANIFEST.json`,
`reviews/rank-cuts/rup-results.json`, and
`results/origin/rank-cuts-preflight/root-build-record.json`.
The root build reproduced the 657,130-byte formula with SHA-256
`569f3586bb9d06a57863c3b9aba9e6e058f3419dd0206be9bd19c073357eee68`.
All eight tests and denied-warning Clippy passed; the 148-byte tiny negative
certificate replayed successfully. These are correctness controls, not engine
performance measurements. Root binary SHA-256 is
`f057db6823e2df2092725b79aeff67e7f1712d261585b3a4c90f25e8559a3b7f`.

The complete final and superseded 97-cut preflights are losslessly stored in
`reviews/rank-cuts/preflight-raw.tar.xz`. `archive.json` lists all 129 member
lengths and hashes, each checked after extraction. Scratch paths in the author
and reviewer records are provenance paths; the archive preserves the original
relative names. The current source is `prototype/src/origin.rs`; old source
variants are retained inside the archive and prior Git checkpoints.

From this research directory, restore and replay without any solver invocation:

```sh
mkdir -p work/rank-cuts-preflight
tar -xJf reviews/rank-cuts/preflight-raw.tar.xz -C work/rank-cuts-preflight
python3 replay_rank_cuts.py work/rank-cuts-preflight/validation
```

The wrapper requires the exact base/augmented/trail hashes, exact original
clause prefix and exact appended clause sequence, then directly replays every
persisted reason trail. It does not call the propagation producer or a SAT solver.
The reviewed Python replayer remains part of the trusted base; no Lean/kernel
proof is claimed.

After CP11 has been committed, pushed and the issue updated, run exactly once
from the repository root:

```sh
python3 research/round2-math-foundations/run_origin.py rank-cuts
```

The only instance is `(m,u,d)=(4,4,1)` with the same valid singleton canonicalization,
300-second wall budget and 32-MiB per-file limit. The runner saves a source/compiler/
binary/model/cut-proof manifest before search, exports the exact formula, and
refuses to search unless its SHA-256 matches the independently checked target.
Existing manifests are never overwritten. There is no automatic retry or change
in budget after a cap or timeout.

A complete positive family requires the unchanged full-embedding and exact-key
position checker plus an independent replay. A complete negative native proof
requires the unchanged input-axiom-frozen checker; composition with the accepted
145 base-only RUP proofs then gives a statement about the base rank model only.
Incomplete output, unsupported UNSAT, time exhaustion, file-output exhaustion,
and checker failures all yield **no mathematical verdict**. Preserve all bytes,
record actual termination, and obtain result review before updating conclusions.
