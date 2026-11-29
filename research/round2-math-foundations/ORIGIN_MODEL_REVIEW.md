# Independent mathematical review of the finite contextual-origin model

Date: 2026-11-29 UTC.

Input inspected: `/workspace/scratch/cc4c10fe9090/nazo-state/research/round2-math-foundations/FINITE_MODEL.md` only. No origin implementation, encoder, solver, witness, proof trace, other branch, or other researcher's candidate was read. This review evaluates the mathematical specification and offers necessary conditions; it is not an implementation audit or a decision of `(m,u,d) = (4,4,1)`.

## Verdict

The proposed SAT formula is equivalent to existence of a closed, decodable representation set in the stated finite sequential model. It correctly permits several layouts of the same logical keyset while allowing at most one exact-key assignment for each visible residue/empty array. A fixed state-dependent successor policy suffices; no retained hidden controller history is required. Opaque payloads can be lifted through this construction without conflating the two homes of a residue.

No fatal mathematical defect was found. The two-singleton symmetry argument is valid provided that the selected two keys are the two homes of the **same** residue, and that canonicalization only requires the two designated singleton arrays to be active. The written permutation argument does not by itself justify forbidding all other singleton arrays.

The finite statement should explicitly specify the legal update domain and distinguish quiescent sequential states from concurrent intermediate machine states. These are scope clarifications rather than objections to the finite closure theorem. The accepted result of a solver still depends on an independent encoding/witness/proof audit, which is outside this review.

## 1. A precise version of the objects

Let `P = {0,...,m-1}` be positions and `K = {0,...,u-1} x {0,1}` be exact keys. A key-placement state `s` is an array over `K` and one empty symbol, with no exact key occurring twice. Write `keys(s)` for its logical keyset and `pos_s(k)` for the position of a key in that set.

The visible projection `vis(s)` replaces `(q,h)` by `q` and keeps the unique empty symbol. It erases `h` but not position, occupancy, residue identity, or residue multiplicity.

For definiteness, the nontrivial legal updates are:

- insert exact key `k` absent from `keys(s)`, when `|keys(s)| < m`;
- delete exact key `k` present in `keys(s)`.

For insertion, successor keyset is `keys(s) union {k}`. For deletion it is `keys(s) minus {k}`. A physical successor is eligible precisely when these keyset conditions hold and

\[
\#\{j\in keys(s)\cap keys(t):pos_s(j)\ne pos_t(j)\}\le d.
\]

Queries, absent deletes, existing-key replacements, and full-capacity insertion failures can be defined to leave the placement unchanged, with their appropriate return values. If the intended API instead admits eviction, resizing, failure on a non-full table, or another operation domain, those behaviors require a separate specification. The feasibility theorem concerns the legal insert/delete domain above.

Calling `s` a key-placement state is slightly more precise than calling it a complete concrete machine state: actual native values and transient execution registers are deliberately omitted. Section 4 proves why this abstraction is adequate for the stated model.

## 2. SAT implies a correct finite representation system

Let an assignment satisfying the formula select the set

\[
\mathcal A=\{s:A_s=\mathrm{true}\}.
\]

The empty array belongs to `A`. The pairwise exclusion clauses make `vis` injective on `A`: if two selected exact-key arrays have the same visible projection, they must be the same array. Hence a fixed partial decoder exists,

\[
D(vis(s))=s\quad(s\in\mathcal A).
\]

Its value on an unselected projection can be arbitrary or an invalid-state result; such projections never arise at an operation boundary in the constructed execution. This decoder does not have to be small or fast at the current feasibility stage.

For each selected state and each legal operation, its closure clause has at least one selected eligible successor. Fix a total order on states and choose the first such successor. This yields a finite deterministic function `F(s,o)`. The implementation obtains `s` from the visible array using `D`, then uses `F`; it does not store an extra controller state. A fixed decoder/policy table is program information, which the model expressly permits without a size bound, rather than mutable hidden metadata.

Induction over any finite operation sequence proves that all quiescent states remain selected and decode correctly. The same stepwise definition handles arbitrary-length ongoing sequences. Full logical state coverage is not a missing SAT constraint: starting from empty, insert the keys of any set of size at most `m` in any fixed order. Closure supplies a selected representation after every step and therefore at least one representation of the requested set.

Inactive arrays impose no closure requirement, exactly as intended. Selected arrays that happen to be unreachable from empty do not invalidate the construction. One can restrict `A` to the states reachable under the chosen policy; that subset retains decoding uniqueness and closure under that policy.

## 3. A valid finite implementation implies SAT

Take all key-placement arrays reachable at completed-operation boundaries from empty, over all legal operation sequences and payload choices. The empty array is reachable.

The fixed contextual decoder ensures no two different reachable exact-key assignments have the same visible projection. For any reachable array and any legal operation, choose a concrete execution reaching that array, supply the operation with an admissible payload where needed, and use the implementation's next completed state. Correctness and the relocation bound make this state an eligible successor, and reachability puts it in the same set.

Assigning `A_s = true` exactly to these reachable arrays therefore satisfies every clause. This argument remains valid if the implementation has several possible successors: closure requires existence, and the forward construction then chooses a deterministic one. It does not assume that an arbitrary implementation already uses the lexicographic policy.

This converse presupposes the model's fixed decoder from visible residues/empties. An implementation whose decoder uses a mutable directory, payload contents, retained operation history, or extra empty-slot states belongs to a different model, so this equivalence makes no statement about it.

## 4. Several layouts per keyset, single assignment per visible array

Several selected states may have the same exact keyset. They can encode useful information through their different **visible** arrangements; that is permitted contextual state. The decoder identifies the present arrangement, and the update policy can depend on it. No additional hidden state is involved.

It is generally unjustified to keep only one representation per keyset. Deleting alternatives can destroy closure because distinct incoming layouts or requested operations may require different available successors. The main encoding correctly avoids this extra restriction. A negative result obtained after imposing one-layout-per-keyset would require a separate normalization theorem before it could decide the unrestricted question.

Conversely, even two states with the same logical keyset must be mutually excluded if their visible projections coincide but their home assignments differ. Consider two records `(q,0)` and `(q,1)` with unequal native values. Swapping their exact identities between two positions leaves the visible residues unchanged. A decoder seeing only those residues cannot know which opaque value belongs to a query for `(q,0)`. Membership-only set semantics would miss this ambiguity; the stated value-bearing map semantics requires the stronger uniqueness condition.

### Payload lifting

For each abstract key-placement state `s`, attach an arbitrary map `V:keys(s)->Values`. The physical record at `pos_s(k)` stores residue `q(k)` and the native payload `V(k)`. Because `D(vis(s))=s`, a query for an exact key obtains its correct position and hence its correct value.

An eligible transition carries every surviving exact key's record, including its payload, to the prescribed successor position. An inserted key receives its newly supplied value; deletion removes or returns the deleted key's value. Replacement changes `V(k)` at the same position without changing `s`. Thus induction lifts the entire abstract policy to arbitrary payload identities without reading or encoding those identities in the decoder.

This is why counting changed positions of exact keys, rather than changed residue positions, is essential. Two survivors with the same residue can carry different opaque values; exchanging them changes two survivor positions even though a residue-only picture might look unchanged.

The lift proves extensional sequential map semantics for arbitrary native values. It does not prove a separate API promise of stable record addresses across mutations, concurrent reference validity, crash recovery, or transaction isolation. Such promises are not part of this finite model and would need their own implementation-level argument.

## 5. Why the one-changed-survivor criterion is physically realizable

For `d = 0` there is nothing to move. For `d = 1`, suppose exactly one surviving exact key moves from position `a` to distinct position `b`.

On insertion, `b` cannot be occupied in the old state by an unchanged survivor, because that survivor must retain `b` in the successor. It also cannot be occupied by any other changed survivor, since there is none. Therefore `b` was empty. Move the survivor from `a` to `b`, then install the new record in its final position, which is either `a` or a different old empty position.

On deletion, `b` is either an old empty position or the position of the deleted record. Remove the deleted record first, then move the survivor to `b`. Every move is into an empty position at the time it occurs.

A swap of two surviving records necessarily changes two survivor positions and is not allowed. The argument is symmetric when an insertion edge is read backward as deletion: for adjacent exact keysets, the position-difference eligibility relation is undirected. Ordinary short-lived execution registers do not constitute retained hidden decoder history, but intermediate instruction states are not automatically valid query-visible states; operations are abstractly sequential/atomic here.

Thus the stated position criterion and an executable one-record relocation agree mathematically for `d <= 1`. The procedural generator still needs its separate code audit to show that it enumerates exactly those states.

## 6. Two-singleton symmetry

Let the two selected keys be explicitly `a=(q0,0)` and `b=(q0,1)`. Closure from the empty state supplies at least one selected singleton array for `a` and one for `b`. Choose their occupied positions `p_a` and `p_b`. They cannot be equal: if both singletons occupied the same position, their visible projection would be the same array containing `q0` there, contradicting uniqueness.

For `m >= 2`, a global permutation of positions can send `p_a` to `0` and `p_b` to `1`. Applying it to every selected array preserves visible-projection equality/inequality, keysets, emptiness, every survivor-position difference count, and all legal operation relations. The transformed set is therefore feasible and contains the required two singleton arrays.

The proof justifies adding **two positive unit clauses** requiring those arrays active. It does not, by itself, justify adding negative clauses forbidding all other singleton arrangements. Nor does it justify using two arbitrarily numbered keys with different residues: their chosen singletons can have different visible symbols at the same position, so the argument that their positions differ would fail.

Recommended wording in the specification:

> Require the singleton array for `(q0,0)` at position `0` and the singleton array for `(q0,1)` at position `1` to be active; do not disable other singleton arrays. These two requirements preserve feasibility by a global permutation of positions.

This also assumes the finite model imposes no extra distinguished-position condition tying `h` to a fixed physical location. None is present in the inspected specification. If a later model adds one, its symmetry group must be reconsidered.

## 7. Analytical checks and a useful reduction for (4,4,1)

### 7.1 Exact static counting criterion

Fix a residue-multiplicity pattern with `a` residues occurring once and `b` residues occurring twice, so `k=a+2b <= m`. There are `2^a` exact logical keysets with that pattern: each singleton residue chooses one home, while both homes of each doubled residue are present.

The number of different visible arrays having this pattern is

\[
M_{m,a,b}=\frac{m!}{(m-a-2b)!\,2^b}.
\]

Every such logical keyset can be represented by every such visible arrangement, with the duplicate-residue home orientation chosen canonically. Thus in the absence of update constraints, a decoder exists for the pattern **if and only if** `M_{m,a,b} >= 2^a`: necessity is injectivity, and sufficiency is an arbitrary injection from the logical keysets to visible arrays. Different multiplicity patterns have disjoint projections and can be handled independently.

For `m=4`, all admissible patterns pass this test. In particular, four distinct residues have `24` visible permutations for `16` home assignments. The `(4,4,1)` question is therefore dynamically constrained; this static information count cannot prove impossibility.

### 7.2 The zero-move obstruction can be proved directly

For positive capacity `m < 2u`, choose a full exact keyset containing one home `k=(q,h)` and omitting its other home `k'=(q,1-h)`. Such a set exists because `m <= 2u-1`. Delete `k`, then insert `k'`. With no survivor relocations, the deletion creates a single hole and insertion must fill that hole. The final visible array equals the initial one, but the exact keyset has changed, contradicting the decoder condition.

Therefore `d=0` is impossible when `m<2u`, and dedicated positions give feasibility when `m>=2u`. This independently recovers the proposed `(4,3,0)` negative anchor without consulting its first-round proof. It is prior-style elementary reasoning, not an originality claim.

### 7.3 Dynamic constraints first become nontrivial above size two

With `d=1`, any selected singleton can reach **any** target placement of a two-key set containing its key: there is only one survivor, so its position may change arbitrarily. Likewise deletion from a two-key placement can reach any selected singleton of the remaining key. Thus sizes zero/one/two require static representability but impose no further positional compatibility across those adjacent layers. The substantive dynamic restrictions in a four-slot table lie between sizes two/three and three/four.

### 7.4 A necessary star-transposition condition on the full four-residue class

Focus on full states with exactly one copy of each of the four residues. A visible layout is a permutation `pi` of the four residue symbols, hence one of `24` elements of `S4`. Every active permutation is assigned one home vector `H(pi) in {0,1}^4`; different permutations may have the same vector, and all `16` vectors must occur at least once. Consequently at most eight of the 24 available permutations can be additional representations beyond one per vector, and at least eight vectors have a unique representative if all 24 are used; with fewer active permutations, at least as many vectors are unique.

Delete the key with residue `q`. Identify the resulting empty symbol with the absent residue `q` to view a three-record visible layout again as a permutation `rho`. One allowed deletion either leaves every survivor fixed or moves one survivor into the deleted record's position. Hence

\[
\rho=\pi\tau,\qquad
\tau\in\{e,(q r):r\ne q\},
\]

with composition convention fixed consistently. Reinserting the other home of `q` has the same four possibilities from `rho`. Closure therefore requires an active full permutation `pi'` with

\[
H(\pi')=H(\pi)\oplus e_q,
\]

where the relative permutation from `pi` to `pi'` is either a transposition involving `q` or a 3-cycle involving `q`. Identity is impossible because it would give the same visible layout two different home assignments. There are exactly `3+6=9` eligible distinct relative permutations.

The intervening partial layout must itself be active and decode the other three home bits correctly. A transposition pair has two possible intermediate layouts of this form; a 3-cycle pair has one. The intermediate layout cannot simultaneously encode two different three-bit assignments. These requirements yield a useful necessary information-matching problem on 24 full permutations and their three-record faces.

This is a **necessary relaxation**, not a solution of the full instance. It omits insertions creating a repeated residue and constraints with two-record states. It also must retain multiple full permutations per home vector. Requiring exactly one representative, imposing parity on home labels, or assuming a particular orientation convention would be additional unproved restrictions.

I did not obtain an analytical contradiction or a complete construction for `(4,4,1)`. The 24-versus-16 packing and the colored star-transposition condition suggest a focused route for interpreting a solver witness or extracting a smaller human proof, but neither settles feasibility. No search was run during this review.

## 8. Disposition for the research record

- **Mathematical encoding:** accepted for the explicitly finite sequential model, subject to the clarifications above.
- **Several representations per keyset:** necessary to leave unrestricted; handled correctly by the specification.
- **Single home assignment per visible array:** necessary and sufficient for the stipulated contextual decoder, including arbitrary opaque values.
- **Query/replacement policies:** an unchanged placement always supplies a valid policy in this model.
- **One-move equivalence:** mathematically sound for insertion/deletion and `d <= 1`; procedural coverage remains an independent code question.
- **Two-singleton canonicalization:** accepted as two positive requirements for opposite homes of one residue; do not infer a stronger pruning rule.
- **Analytical `(4,4,1)` result:** unresolved by this review; useful necessary permutation condition recorded.
- **Engine consequence:** none established yet. A finite positive witness needs extraction and a cost analysis; a finite negative result excludes only this model and parameter instance.
