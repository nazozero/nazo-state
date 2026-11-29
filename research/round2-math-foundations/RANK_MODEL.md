# Exact finite-to-unbounded bridge under rank-equivariant representations

Date: 2026-11-29 UTC. Mathematical proposal and proof for the same four-slot contextual-origin research, generalized to capacity `m`. No implementation or other branch was inspected. No solver was run for this proposal. Its feasibility is unresolved.

## Main conclusion

For the current model, a finite alphabet of **m residue symbols suffices**, provided that representation membership is explicitly coupled under increasing relabelings of the residues used in a state. Legal insertion occurs only below capacity; deletion removes a key. Therefore the union of the residues appearing before and after any nontrivial update has size at most `m`.

A satisfying finite model with this coupling yields a uniform decoder and update policy for **every totally ordered residue universe**, including arbitrarily large finite universes. Conversely, the finite coupled model is necessary for a **uniformly rank-equivariant inductive representation family**. It is not a lower bound against all contextual decoders, all comparison-based programs, or all layouts that may retain effects of history.

The distinction is substantive: the valid 48-state S4/face witness just constructed is not rank-equivariant. Two of its faces collide after rank normalization; an explicit example appears below. Thus a finite `(4,4,1)` SAT result alone does not establish an arbitrary-universe construction.

## 1. Definitions: what is required to be equivariant

Let `U` be a totally ordered residue universe. Exact keys are `(q,h)` with `q in U` and `h in {0,1}`. States have `m` positions, no repeated exact key, and one canonical empty representation. The payload remains opaque and is not part of normalization.

For an exact key-placement array `s`, let its distinct used residues be

\[
q_0<q_1<\cdots<q_{r-1}.
\]

Define `norm(s)` by replacing each `(q_i,h)` by `(i,h)` **at the same physical position**. Empties and home bits are unchanged. Define visible normalization in the same way after erasing the home bits.

Normalization is a mathematical representative or a table-index calculation. It does not require rewriting the stored residues or changing exact user keys.

A uniform rank-equivariant inductive representation family is specified by one set `C` of normalized exact states. For every universe `U`, a concrete state is permitted exactly when `norm(s) in C`. In addition:

- empty is permitted;
- the visible normalized array uniquely determines the exact normalized assignment on permitted states;
- every legal insertion/deletion from every permitted state has a permitted successor with the required survivor relocation bound.

Several permitted layouts of the same logical keyset remain allowed. The family requirement says which relabeled states must be treated alike; it does not impose one layout per keyset.

This is equivariance under increasing bijections between **used finite residue subsets**, preserving homes and positions. It is not merely invariance under increasing permutations of a fixed finite alphabet. The only increasing permutation of `{0,...,m-1}` is the identity, so that weaker condition would impose no useful coupling.

## 2. The finite coupled formula

Take the original finite exact-state encoding on residue alphabet

\[
L_m=\{0,\ldots,m-1\}.
\]

Keep its empty-state, decoder uniqueness, and every concrete finite-label insert/delete closure clause. Add

\[
A_s\leftrightarrow A_t\qquad\text{whenever}\qquad norm(s)=norm(t).
\]

It is enough to connect all members of each normalization class to one representative with equivalences; an all-pairs expansion is unnecessary. An alternative implementation may use one Boolean variable per normalized exact state, but this does not change the mathematical constraint.

The existing concrete finite-label transition relation evaluates survivor identity before any normalization. Retaining those clauses while adding membership equivalences is a direct way to avoid identity errors in a new quotient transition generator.

### Theorem

For the stated insert/delete model and `d = 0` or `1`, the following are equivalent:

1. The finite coupled formula on `m` residue symbols is satisfiable.
2. There exists an inductive, decodable set of normalized states closed under every normalized legal operation type with at most `d` survivor relocations.
3. There exists a uniformly rank-equivariant inductive representation family over all totally ordered residue universes, with a deterministic update policy depending only on normalized state-and-operation information.

The theorem concerns this restricted family of representations. No feasibility or infeasibility verdict for its formula is claimed here.

## 3. Why the local alphabet bound is m

For insertion, let the old occupancy be `k < m`. The distinct residues of the old records plus the new exact key number at most `k+1 <= m`. Inserting the other home of an existing residue adds no new residue at all.

For deletion, every residue appearing before or after occurs in the old state, whose occupancy is at most `m`.

Therefore any one of these transitions, including the requested exact key, can be embedded by an increasing relabeling into `L_m`. This is a local bound on one transition; it does not limit how many different residues an unbounded execution may encounter over time.

The bound `m+1` would be needed for a different primitive that atomically replaces a key in a full table with a new residue while constraining the whole replacement as one operation. Such a primitive is absent here. Simulating it by separate deletion and insertion changes the relevant primitive-operation accounting and does not silently extend the present theorem.

Queries, absent deletes, replacement of an existing exact key's value, and rejected full-table insertions can retain the layout. A query for an absent residue does not require an extra state variable or a larger update alphabet: equality comparison with the stored residues establishes absence. If a later API assigns layout-changing behavior to such operations, it must be included separately.

## 4. Sufficiency: lifting the finite witness

Let a satisfying finite assignment be given. Membership equivalences define a set `C` of normalized exact states. Every normalized state uses at most `m` residues, so it itself occurs as a finite representative.

### Decoding

Suppose two members of `C` had the same visible normalization but different home assignments. Their canonical representatives over labels `0,...,r-1` would be two active finite states with the same visible projection, contradicting the original decoder exclusions. Thus the normalized visible array determines a unique home assignment.

For any actual universe `U`, rank-normalize the visible residues, apply this decoder, and associate the recovered home bits with the actual residues at the same positions. This yields the correct exact identities without inspecting the opaque values.

### One update

Take any permitted actual state `s` and a legal operation `o`. Let `W` be the union of the distinct residues involved before/after; for insertion this includes the requested new residue. By the bound above, `|W| <= m`.

Use the unique increasing bijection

\[
\lambda:W\longrightarrow\{0,\ldots,|W|-1\}.
\]

Relabel the current state and requested key by `lambda`. The relabeled current state is active in the finite formula because it has the same normalized exact state as `s`; its labels need not be consecutive within the current state if the requested new residue occupies an intervening rank.

Finite closure gives an active eligible successor `t'`. Its exact keyset is exactly the update of the relabeled current keyset, so all its residues belong to `lambda(W)`. Relabel it back using `lambda^{-1}`. The resulting actual state has the correct keyset and belongs to the uniform family because normalization is preserved. Relabeling never changes the physical position of any surviving exact identity, so the relocation bound is preserved.

This proves closure on every universe. Induction gives arbitrary-length legal update sequences from empty.

### A policy can be made rank-equivariant

For the canonical union-labeled current state and operation, choose the first eligible selected successor in a fixed total order of finite exact arrays. Apply the inverse union relabeling as above.

Two actual state/operation pairs related by an increasing relabeling yield the same canonical union-labeled pair. Hence they choose the same normalized successor and the same physical movement pattern. This constructs an equivariant deterministic policy from an equivariant closed family; equivariance of a previously chosen finite lexicographic policy is not assumed.

The operation context matters. Normalizing the current state alone and then choosing a finite successor based on accidental numeric gaps could fail to make the policy equivariant.

## 5. Necessity and the limit of a negative result

Given a uniformly rank-equivariant inductive family, restrict it to states over `L_m`. Empty and every required finite closure transition remain valid. Its decoder forbids two active exact assignments for the same visible finite array. Membership depends only on normalized exact states, so every added equivalence holds. This produces a satisfying assignment.

This argument relies on an **inductive permitted family**, closed from every permitted state, and on its stated rank equivariance. Merely observing that source code uses comparisons does not establish these hypotheses. A particular reachable family may depend on historical observations, distinguished numeric values, the availability of labels between past values, or other information represented in the visible layout. Without proving that such reachable sets are uniform under the relevant finite order isomorphisms, quotienting them can overapproximate reachability and introduce obligations that the actual implementation never faces.

Therefore an UNSAT result would rule out the uniformly rank-equivariant family defined here. It would not by itself rule out arbitrary numeric-residue contextual decoders or all unbounded-universe algorithms.

There is a possible additional route to necessity under explicitly stronger hypotheses: on a dense homogeneous ordered universe, an equivariant transition system from an invariant empty state has an automorphism-invariant reachable family; finite increasing maps can then extend to whole-universe automorphisms. That argument requires the universe and policy assumptions to be stated and proved. It is not used to enlarge the claim of the present theorem.

## 6. Operation types and identity preservation

At a normalized state with `r` distinct residues, a legal insertion has two forms:

1. Insert the missing home of an already present residue. The rank is unchanged and the requested home identifies the new exact key.
2. Insert a new distinct residue in one of the `r+1` rank gaps, with either home bit. The union ranks shift old residues at or above that gap upward by one.

Every gap must be represented, including the two exterior gaps. Enumerating insertions only from the consecutive canonical labels of the current state would miss interior-gap contexts. The full finite formula with equivalence coupling represents them by another embedding of the same state class into `L_m`.

Deletion must retain the requested key's rank **in the before/union context**. Removing one home of a doubled residue retains that residue rank; removing its last home causes later ranks to shift under after-state normalization.

For example, if the only residue of rank 0 is deleted, every remaining normalized rank decreases. None of those renumberings is a physical record movement. Comparing independently normalized before/after key IDs would misidentify survivors. A correct quotient transition procedure must compare positions using stable union labels or an explicit rank correspondence, then normalize the successor only to find its state variable.

Duplicates create no new alphabet requirement, but exact `(residue,home)` identity must be maintained throughout. Swapping the two surviving homes of one residue is two survivor relocations even if the visible residue array does not change. Opaque unequal values make that distinction observable.

## 7. Size of the normalized state space

Let occupancy be `k`, with `r` distinct residue ranks, `a=2r-k` singleton residues and `b=k-r` doubled residues. Then `a+b=r`, `a+2b=k`, and each doubled residue contains both homes.

For this `(k,r)` there are

\[
E_{m,k,r}=\frac{m!}{(m-k)!}\binom rb\,2^a
\]

normalized exact arrays: choose which ranks are doubled, choose homes for singleton ranks, and place the `k` distinct exact keys. The corresponding number of normalized visible arrays is

\[
V_{m,k,r}=\frac{m!}{(m-k)!}\frac{\binom rb}{2^b}.
\]

For `m=4`, summing over admissible `r` gives:

| Occupancy | Normalized exact states | Normalized visible patterns |
|---:|---:|---:|
| 0 | 1 | 1 |
| 1 | 8 | 4 |
| 2 | 60 | 18 |
| 3 | 288 | 48 |
| 4 | 696 | 66 |
| **Total** | **1,053** | **137** |

For comparison, the concrete four-residue finite model has `sum_{k=0}^4 binom(8,k) 4!/(4-k)! = 3,393` exact key-placement arrays. These are exact combinatorial counts, not a prediction of SAT runtime. Keeping the original concrete clauses plus equivalences and building a quotient formula are two equivalent mathematical encodings; a separate implementation review is still required.

## 8. Explicit failure of automatic lifting for the existing 48-state witness

The finite S4/face construction in `permutation-relaxation-notes.md` contains these two selected three-record states:

- Missing actual residue `1`, canonical face label `H=0`, placeholder permutation `rho=0321`. The physical visible array is `[0,3,2,empty]`, and every surviving home is `0`. Its used residues are `(0,2,3)`.
- Missing actual residue `2`, canonical face label `H=2`, placeholder permutation `rho=0231`. The physical visible array is `[0,3,1,empty]`; actual residue `1` has home `1`, while residues `0,3` have home `0`. Its used residues are `(0,1,3)`.

Both normalize to the same physical visible array

\[
[0,2,1,\mathrm{empty}].
\]

But the record of normalized rank `1`, at physical position `2`, has home `0` in the first state and home `1` in the second. A decoder based solely on the normalized visible array cannot accept both assignments.

This is not a defect in the original finite witness: its two concrete visible arrays differ. It is a concrete demonstration that the new coupling is a stronger restriction, and that finite feasibility alone does not supply a rank-equivariant arbitrary-universe result.

## 9. A mandatory representation multiplicity in the rank-equivariant model

There is also an analytical consequence beyond the explicit witness collision. For `m=4,d=1`, each of the full normalized home vectors `0000` and `1111` must have at least **two** permitted layouts. Thus any feasible rank-equivariant family needs at least 18 full layouts in the all-distinct-residue class, out of its 24 possible visible permutations.

**Proof.** Fix a home bit `b`. Closure from empty supplies some permitted three-record normalized state with three distinct residues, all with home `b`. Let its three old records occupy positions `(r0,r1,r2)` in increasing residue order.

Consider inserting a new smallest residue of home `b`, and separately inserting a new largest residue of home `b`. Both operation types must be supported. If the resulting all-`b` full normalized keyset had only one permitted layout `pi`, the target positions of the three old exact identities would respectively be

\[
(\pi(1),\pi(2),\pi(3))\quad\text{and}\quad
(\pi(0),\pi(1),\pi(2)).
\]

These target vectors differ in all three coordinates because `pi` is a permutation. Each would have to differ from `(r0,r1,r2)` in at most one coordinate. Hamming distance and the triangle inequality would then give `3 <= 1+1`, a contradiction.

For the finite `u=4` coupled formula, the two insertion contexts need not use the same concrete three-residue subset: one omits the smallest label and one omits the largest. The rank-equivalence constraints are precisely what require the same permitted normalized partial arrangement in both contexts. Therefore this argument does not apply to the uncoupled finite model, whose two partial arrangements can differ.

### General run-length bound

A further generalization, proposed by the research lead and independently checked here, is the following. In a full all-distinct-residue home word `w` of length `m`, let an equal-bit run have length `L`. The number of permitted full layouts for that word must be at least

\[
\boxed{\left\lceil\frac{L}{2d+1}\right\rceil.}
\]

In particular, a homogeneous full home word requires at least `ceil(m/(2d+1))` layouts.

Delete one bit from the run. Every deletion position within that run gives the same partial home word, so fix one permitted partial layout `p` for that word. There are `L` insertion rank gaps within the run that restore `w`, and every one must be supported from `p` by rank-equivariant closure.

For a fixed full permutation `pi`, let `v_j(pi)` be the length-`m-1` vector of target positions of the old records when the newly inserted residue has final rank `j`. This is `pi`'s position vector with coordinate `j` deleted. If `j<k`, the vectors `v_j(pi)` and `v_k(pi)` differ at exactly the `k-j` old-rank coordinates between the two deletion positions, because adjacent entries of a permutation are distinct. Hence

\[
\operatorname{dist}_H(v_j(\pi),v_k(\pi))=k-j.
\]

If the same full layout `pi` supports both insertion gaps from `p`, each target vector differs from the old-record position vector of `p` in at most `d` places. The triangle inequality forces `|j-k| <= 2d`. Therefore the set of gap indices served by one full layout has diameter at most `2d`, and contains at most `2d+1` integers. Covering the `L` required gaps needs at least the displayed number of layouts.

The proof uses endpoint position changes as a necessary consequence of the relocation budget; it does not assume any additional execution shortcut. It applies in particular to the present `d=0/1` model. This is a necessary multiplicity bound, not an impossibility proof or a sufficient construction. It independently explains why restricting the quotient model to one layout per full home vector would be unsound.

## Research disposition

The bridge is a precise sufficient route to a uniform construction, with an equally precise restricted necessity statement. Its local alphabet bound is `u=m` for the currently specified operations. The coupled model's SAT status is unknown. No broad lower bound, storage-engine performance conclusion, or mathematical originality claim follows from this proposal alone.

## CP9 preregistered certificate experiment

After this protocol, the source, independent reviews and parent build record are
committed and pushed, run exactly one `rank-open` suite invocation:

```sh
python3 research/round2-math-foundations/run_origin.py rank-open
```

The instance is `(m=4,u=4,d=1,canonical=true)`, with1,053 Boolean variables and
all31,579 original concrete clauses retained after literal substitution. Its
ordered DIMACS bytes must match SHA256
`1755edca6b0c1a484f74c2656c79737be251985ae9188923569eb627b9cd7353`.
The runner exports/hash-records that formula before a single300s invocation,
with a32MiB per-file child resource cap. `rank-solve` writes a native proof.
Its model and result classes explicitly say uniform rank-equivariance.

A positive result requires normalized-decoder uniqueness, all finite embeddings
and independent exact-key closure, followed by a separately coded replay. A
negative result requires frozen-input proof replay against this restricted CNF
and independent review; it cannot refute the original unrestricted finite model.
Resource failure/timeout gives no verdict. Do not overwrite earlier experiments
or launch another solver before preserving and inspecting this one. The search
is finite correctness research on shared hardware, not a performance experiment.
