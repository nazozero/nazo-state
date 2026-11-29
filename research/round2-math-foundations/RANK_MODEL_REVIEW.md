# Independent review of the rank-equivariant finite model

Date: 2026-11-29 UTC. Scope: the parent's current independent research track only. No other research branch/issue was read. This review uses mathematical derivation and cheap enumeration, not SAT search. The proof note reviewed is `/workspace/scratch/cc4c10fe9090/rank-equivariant-bridge.md`, sections 1–7. Section 8's two displayed arrays do normalize to a decoder collision; their membership in an external construction was not independently rechecked here.

## Decision and exact theorem scope

**The finite coupling theorem is sound with the stated restriction to uniformly rank-equivariant inductive representation families.** For capacity `m`, legal absent-key insertion only below capacity, and present-key deletion, the concrete finite alphabet of `m` ordered residues captures every required one-step context. Equality of representation membership under finite increasing relabelings must be imposed explicitly. It does not follow from a finite witness or from a program informally described as comparison based.

The theorem is an equivalence between the finite coupled formula and an inductive representation family specified by a single set of normalized exact layouts, valid over every totally ordered residue universe. Such a closed family admits a deterministic equivariant policy. This is a representation-existence theorem, without any claim about practical decoding cost, query/update time, concurrency, persistence, or originality.

## Why `u=m` is sufficient

A state contains at most `m` exact keys `(q,h)`, with opaque payload identities and `h in {0,1}`. If an insertion is legal, the old occupancy is at most `m-1`, so the old residues plus the requested residue number at most `m`. For deletion, the requested residue already occurs in the old state. Hence the union of before/after residues and the request has at most `m` elements.

Relabel that union increasingly to `{0,...,k-1}`, where `k<=m`. The current state is then one of the concrete states in the finite alphabet, even if its own used labels have a gap occupied by the requested new residue. A finite successor has exactly the updated exact-keyset, so it uses only labels from the same union and can be mapped back. Physical survivor positions are unchanged by either relabeling.

This local argument remains valid through arbitrarily many updates that encounter arbitrarily many different residues over time. It does not assert a bound on the execution's total number of distinct residues.

Atomic replacement of one full-table key by a new residue is a different primitive: its union can contain `m+1` residues. It is outside this proof unless separately modeled. No-op reads, absent deletion and rejected insertion do not require that larger alphabet if they leave the layout unchanged.

## What the coupling must say

Let `norm(s)` replace each used residue by its order rank among the residues present in `s`, preserving the home bit, physical position and empty entries. The additional constraint is

`A_s <-> A_t` whenever `norm(s) == norm(t)`.

This concerns increasing bijections **between the used finite subsets**. Increasing permutations of the whole finite chain are only the identity and would impose no useful condition.

The finite decoder exclusions, together with this membership coupling, imply a unique home assignment for every selected normalized visible layout: two conflicting normalized exact layouts can be embedded into the same consecutive residue alphabet, where they would violate an original concrete decoder exclusion.

The converse also holds within the defined class. Restrict any uniform inductive family to the finite universe `{0,...,m-1}`. Every finite legal operation remains a legal operation in the family; selected membership depends only on normalization; and the decoder remains unambiguous. This satisfies every base and coupling clause.

This necessity argument does not cover arbitrary history-sensitive layouts, numeric-label dependent constructions, or all comparison-based implementations. A restricted UNSAT result must retain that qualifier.

## Deriving an equivariant policy

A satisfying closed family does not require using an arbitrary finite solver-selected policy. For an actual state/request pair, first normalize the entire **union context**, including an inserted new residue. Choose the lexicographically first eligible selected successor in that canonical context, then map back. Increasingly relabeled state/request pairs produce the identical canonical pair and therefore the identical physical successor choice.

Thus a rank-equivariant policy exists whenever the coupled family exists. Normalizing only the old state and relying on accidental gaps in a fixed alphabet would be insufficient.

## Critical identity counterexample

Separately normalized before/after arrays must never be used to decide which exact identity survived or moved.

Take two slots, `before=[(7,0),empty]`, and insert `(3,0)`.

| After | Actual survivor moves | Moves inferred by intersecting separately normalized IDs |
| --- | ---: | ---: |
| `[(3,0),(7,0)]` | 1 | 0 |
| `[(7,0),(3,0)]` | 0 | 1 |

In the first row, normalized key `(0,0)` denotes the old residue 7 before the operation but the newly inserted residue 3 afterwards. The false comparison therefore hides a real move. In the second row it invents a move. Removing the last copy of a residue produces the analogous deletion error because later ranks decrease.

The minimal safe encoding retains the original concrete transitions and only substitutes membership variables through normalization. It never recalculates surviving identities using independently normalized arrays.

## Independent enumeration

A separate Python generator uses combinations of occupied physical positions and permutations of distinct exact keys. It does not call the Rust state or transition generator. It enumerated all concrete operations and union-normalized their contexts, then compared that set with a separate direct generator covering deletion, the missing home of an existing residue, and both homes in every `r+1` fresh-residue gap.

For `m=4`:

| Quantity | Verified count |
| --- | ---: |
| Concrete exact states over four residues | 3,393 |
| Normalized exact states | 1,053 |
| Normalized visible patterns | 137 |
| Concrete operation obligations | 20,424 |
| Distinct union-normalized state/request contexts | 7,034 |
| Direct all-gap normalized contexts | 7,034 |

The two context sets are exactly equal, not merely equal in size. Every normalized exact state with `r` distinct residue ranks has exactly `binomial(4,r)` concrete embeddings. The occupied-state counts match the proof note: `1,8,60,288,696` exact shapes and `1,4,18,48,66` visible patterns for occupancies 0 through 4.

The formulas independently reproduce those counts. For occupancy `n`, `r` ranks and `b=n-r` doubled residues,

`E(m,n,r)=(m)_n * binomial(r,b) * 2^(2r-n)`

and

`V(m,n,r)=(m)_n * binomial(r,b) / 2^b`.

A partial state with `r` residues has `4r+2` abstract legal operation contexts: deletion of its `n` keys, insertion of `2r-n` missing existing homes, and `2(r+1)` fresh-residue gap/home possibilities. A full state has exactly `m` deletion contexts. Summing these counts gives 7,034.

Reproduction files: `rank-model-review-work/enumerate_rank_contexts.py` and `rank-model-review-work/enumeration-results.json`. No SAT instance was solved in this enumeration.

## Minimal encodings

Two equivalent choices are available:

1. Keep the original finite variables and clauses, adding star-shaped equivalences within each exact-normalization class. This needs `2*(3393-1053)=4680` additional binary clauses at `m=4`. With the previous canonical singleton units, the total is 36,259 clauses and 3,393 variables.
2. Substitute every original literal's variable by one variable for its exact-normalization class, preserving polarity. Keep the original clause sequence, even if clauses repeat. This uses 1,053 variables and the original 31,579 clauses. It is precisely elimination of the equivalences, not a new transition relation.

The second choice is the parent's requested scratch prototype. It must preserve the original concrete before/after semantics. Avoid restricting the family to one layout per logical keyset or one full layout per home vector; neither follows from the theorem. The preexisting canonical singleton position symmetry remains sound because a global permutation of physical positions preserves rank coupling as well as move counts.

## Certificate requirements

A positive normalized certificate must be checked as follows:

- Every listed array is a valid normalized exact state, with distinct exact keys and consecutive used ranks; there are no duplicate arrays.
- Normalized visible arrays have unique exact home assignments.
- Lift each selected normalized state to **every** increasing embedding of its used ranks into `[m]`. For a shape using `r` ranks, exactly `binomial(m,r)` distinct lifts must be present.
- Apply the existing independent concrete keyset/position closure checker to the entire lifted family. This compares survivor identity before any renormalization and covers every concrete request.

That is sufficient for the theorem above; no claim of a positive full-rank anchor is made here. A finite uncoupled witness can fail the rank decoder check and must not be silently upgraded.

A negative certificate must be checked against the coupled or quotient CNF, with the original frozen-input-axiom guard and checked contradiction. Model/encoding kind must be explicit in certificate dispatch so that a proof for the restricted rank formula cannot be labeled as an unrestricted original-model result. The formula export, source hash and binary identity must be frozen before a new run. Solver false without a proof remains no verdict.

The theorem and independent enumeration clear the model stage. Scratch implementation, compiled identity, tiny controls and another source review are separate gates before any open rank search.
