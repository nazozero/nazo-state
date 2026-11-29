# Independent review: derived-cut encoding and proof composition

Date: 2026-11-29 UTC. Read-only review; no code changes or search performed by this reviewer.

## Reviewed source

- `/workspace/scratch/cc4c10fe9090/rank-cuts-prototype/src/origin.rs`
- Final SHA-256: `d10e7b422476e32d87ba5560c359836b50a2a8581bfe7a001f7f93bec9519c10`
- Baseline: `rank-cuts-prototype/origin-before-cuts.rs`
- Baseline SHA-256: `207a2c60441d79f5b52b3ddbcbb864a6e80cf6e579f6c9421d24225cfb6c59ca`
- Mathematical cut proofs: `rank-cut-analysis.md` and `rank-equivariant-bridge.md` §9.

The earlier 97-cut source, SHA-256 `a36c04eeaa363197f6bcece907cb37c68293b64b3f9bcdf077c563c76a7f9825`, was reviewed first and is preserved as `origin-coverage-full-v1.rs`. The final change adds the independently proved homogeneous partial groups and uses the distinct variant `rank_coverage_full_partial_multiplicity_v1`. That exact diff and final hash were reviewed separately before this report was updated. The final family contains 145 cuts; no other conditional cuts were added.

## Encoding verdict

**No blocking correctness issue found in the reviewed cut extension.** The base rank formula is retained without alteration, and only the specified model consequences are appended. The formula variant is explicitly represented in certificate metadata and dispatch.

`rank_cuts_encode` groups the normalized state variables by their exact normalized keysets. The states and CNF variables share the same index order from `rank_encode`, so the positive DIMACS literal `i+1` refers to the intended layout. Adding one positive OR per group is precisely logical-keyset coverage, including duplicate-residue and empty keysets.

For each home bit, the full multiplicity group consists of the complete full normalized keyset `{2*q+home : q in 0..m}`. Its `m!` members are all full position permutations. The partial multiplicity group uses ranks `0..m-1` with occupancy `m-1`; it also has `m!` layouts because there is one empty position. Under the correct common guard `m>2*moves+1`, the implementation appends one OR omitting each member of each group. These are exactly the full and dual partial at-least-two conditions proved for this rank family. No assumption of unique layout, fixed partial state, or additional conditional cut is added.

For `m=4,d=1`, the expected augmentation is 49 coverage clauses, 48 full multiplicity clauses, and 48 partial multiplicity clauses, without auxiliary variables. These counts follow from the mathematical groups, independently of a solver outcome.

## Certificate scope and input binding

The new CLI prefix can occur only in rank mode. The model still enforces `u=m`. The `encoding_variant` distinguishes concrete finite, base rank substitution, and rank coverage/multiplicity augmentation. Unknown or scope-mismatched variants are rejected; missing variants retain historical base behavior.

Positive and negative classifications are distinct for all three variants. Negative checking reconstructs the corresponding exact formula, including its singleton flag and derived-cut variant, before invoking the existing input-frozen proof checker. No change permits arbitrary extra input clauses during proof checking.

Positive rank verification is unchanged. This is appropriate: a verified base rank closed family satisfies the added constraints by the independent mathematical implication proofs, so no new positive model assumption has been introduced.

The source itself does not yet check a separate RUP redundancy sidecar. Its negative certificate directly certifies the augmented formula. Relating such a negative result to the base rank formula requires the retained cut implication proofs, or the additional machine-checked implication step discussed below.

## RUP derivations and observed replay result

A clause `C` is RUP with respect to a base CNF `F` if unit propagation on `F` with every literal of `C` negated reaches a contradiction. This is a sound sufficient condition for `F` to imply `C`.

### Coverage clauses

Negating a coverage clause makes every layout of the target logical keyset false. Choose a fixed chain of keysets obtained by deleting one exact key at each step down to empty. At each step, every parent layout's insertion-closure clause has all successor variables false, so unit propagation makes that parent layout false. Eventually the empty variable is false, contradicting the base positive empty-state unit.

The same reasoning survives rank substitution: all concrete finite embeddings contribute their clauses, and each representative class of the relevant parent/child keyset is included. Thus every one of the 49 normalized coverage clauses is expected to be RUP directly against the base rank formula, without using the other added cuts.

### Homogeneous OR-except-one clauses

Negating such a clause makes every homogeneous full layout except a single possible permutation `pi` false. For each homogeneous partial shape `p`, the min/max target-vector argument proves that at least one of its two extreme-gap closure clauses cannot have `pi` as an eligible target when `m-1>2d`. Every positive literal of that clause is therefore false, so it forces `p` false.

Once all homogeneous partial shapes are false, the preceding backward insertion chain forces empty false. This predicts a direct base-only RUP derivation for each of the 48 full clauses. The argument does not assume the remaining full permutation is true.

For a partial OR-except-one clause, negation leaves at most one homogeneous partial layout `p`. For every full homogeneous permutation `pi`, its two extreme-rank deletion target vectors differ in `m-1>2d` positions, so at least one cannot reach `p`. That deletion-closure clause has every other partial target false and therefore forces the full state false. All homogeneous full states are now false; the backward insertion argument again forces empty false. This predicts the same direct base-only RUP property for the final 48 partial clauses.

The computational check has now been observed: **all 145 clauses are RUP against the base formula independently of one another**, and every generated reason trail passed a direct replay against the original base clauses. The traces contain 35,161 propagated literal steps in total.

Reviewed checker source: `rank-cuts-prototype/validation/verify_added_cuts_rup.py`, SHA-256 `e9045d4eddcc5a21c411c37d774d05f2faa62ee0627ad6857c7f33c4ffa3d5d8`. The producer uses a fresh assignment, remaining-literal counters, satisfaction flags and queue for every candidate. Its compiled base is immutable; it never appends earlier cuts. Duplicate literals are collapsed for propagation and tautologies are skipped, preserving the original clauses separately.

The reason-trail replayer does not use the producer's occurrence tables or counters. It checks that assumptions are exactly the negated proposed clause, each newly assigned literal occurs in its cited original base clause, every other literal of that clause is already false, and the final cited original clause is entirely false. It rejects already assigned propagated variables and out-of-range reasons. Duplicate reason literals are handled correctly, while an unassigned complementary literal prevents a tautology from being accepted as unit.

The self-controls include entailed and non-entailed clauses, empty inputs, duplicate literals, tautologies, an empty clause, contradictory units, and malformed assumptions/unit/conflict records. Their observed outcomes matched the expected values.

This reviewer also loaded the **persisted** JSON traces in a separate invocation, checked their one-to-one correspondence with the actual augmented-CNF suffix, and reran only the reviewed direct replayer for every cut. The producer and SAT solver were not invoked. All 145 stored traces replayed successfully; the invocation returned exit status 0. Its summary is `/workspace/scratch/cc4c10fe9090/rup-independent-replay.json`. This is an independent execution of the reviewed replayer, not a claim that a second implementation of the replayer was written.

Bound artifacts:

| Artifact | SHA-256 |
|---|---|
| Base CNF, 1,053 variables / 31,579 clauses | `1755edca6b0c1a484f74c2656c79737be251985ae9188923569eb627b9cd7353` |
| Augmented CNF, 1,053 variables / 31,724 clauses | `569f3586bb9d06a57863c3b9aba9e6e058f3419dd0206be9bd19c073357eee68` |
| Added 145 clauses | `8355db85723c0a9c14c8f46c1ac39627161b3d59d5354030efc6da4711edaa39` |
| Persisted reason traces | `8f5924fcd749034c8a9a0d6dc6e843a5ff77457436818961bfff07cd96d1570e` |

Both the producer's binding check and the independent persisted replay verified that the augmented clauses are exactly the base sequence followed by the 145 candidate clauses. The redundancy certificate is therefore accepted for these precise inputs. It remains a certificate of equivalence, not a satisfiability verdict.

## Conditions for a compositional machine-checked negative proof

If the prospective redundancy check passes and a future augmented UNSAT proof is accepted, the composition is:

1. The frozen base CNF `F` encodes the reviewed rank model.
2. Each exact added clause `C_i` is independently shown to follow from `F` by RUP, with a fresh assignment state and only the negated candidate clause as temporary assumptions.
3. The augmented input is verified to be exactly the base clause sequence followed by those accepted clauses, with the expected variable count.
4. The native proof checker establishes UNSAT for `F and C_1 and ... and C_145`.
5. Since all `C_i` are consequences of `F`, the base rank formula is UNSAT as well.

Base and augmented CNF hashes, the exact prefix/delta relationship, source hashes, and the redundancy trail must be preserved together. A check of a different CNF, a reused assignment containing assumptions from another candidate, or an unbound additional clause would not support the composition.

The RUP checker/replayer, DIMACS parsing and exact-input checks, base encoder, native proof checker, and the mathematical model/bridge remain identifiable trust components. This is a compositional certificate, not automatically a single Lean kernel replay. The existing native checker's rejection of foreign input axioms should remain intact.

Successful redundancy checks alone say nothing about satisfiability: they certify that the augmentation preserves the model. No negative result or storage-engine conclusion follows until the relevant complete contradiction proof is actually obtained and checked.
