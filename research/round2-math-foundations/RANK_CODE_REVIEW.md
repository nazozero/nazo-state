# Independent review of the rank-coupled origin prototype

Date: 2026-11-29 UTC. Reviewer scope: read-only inspection of the new rank coupling, certificate dispatch, and positive finite-lift checker. No solver or search was run by this reviewer. The source and its copied baseline were inspected; no other research branch or implementation was read.

## Reviewed inputs

- Source: `/workspace/scratch/cc4c10fe9090/rank-origin-prototype/src/origin.rs`
- SHA-256: `207a2c60441d79f5b52b3ddbcbb864a6e80cf6e579f6c9421d24225cfb6c59ca`
- Copied baseline: `/workspace/scratch/cc4c10fe9090/rank-origin-prototype/origin-before-rank.rs`
- Baseline SHA-256: `24c306025b96933aeb312e89b8b3248d5b7c720b98433cb386207e0e33a44c8c`
- Mathematical specification: `rank-equivariant-bridge.md`.

The manifest specifies Rust 1.100.0, Edition 2024, and exact Varisat / varisat-checker version 0.2.2. The source forbids unsafe code. Compilation/test execution is being performed separately by its author; this report does not claim an independent rerun of those commands.

## Verdict

**No blocking correctness issue found in the rank extension at the reviewed hash.** The literal substitution implements the precise finite coupled formula in the bridge proof. The positive checker expands every selected normalized shape to all concrete finite embeddings before applying the position-based closure check. Rank and unrestricted certificate classes are explicitly separated, and negative proof verification reconstructs the correct scoped formula.

This accepts the extension for the stated finite/rank-equivariant research model. It does not assert solver feasibility, a new engine, a hardware benefit, or unrestricted impossibility. Execution gates and checkpointing remain the research lead's responsibility.

## 1. Normalization preserves the required identities

`rank_normalize` collects and sorts the distinct residue IDs `key/2`, assigns their increasing ranks, and reconstructs `2*rank + key%2` at the original physical position. It preserves the home bit and the unique empty marker. Its callers either receive generated valid states or validate the certificate keys before normalization.

For a doubled residue, both home identities receive the same new residue rank and retain different home bits. Normalization therefore does not merge the two exact keys. It is also idempotent on the canonical state forms used as variables.

## 2. Encoding is exact variable identification, not a new transition approximation

`rank_encode` first calls the existing `encode(m,m,moves,canonical)`. That call enumerates and encodes every concrete state and every concrete request before any rank projection.

It then enumerates the distinct normalized exact arrays, maps every original state variable to its normalization class, and substitutes each literal in every original clause while preserving its sign. All original clauses remain, including duplicates or tautologies created by substitution. The new variable order is the same order used for `instance.states`, so extraction of a satisfying solver assignment selects the intended normalized arrays.

This construction is exactly equivalent to adding equality constraints between variables in each normalization class. It cannot omit an insertion rank gap by considering only consecutive current-state labels: all original finite embeddings and their concrete requests already contribute clauses. Likewise, it cannot change the identity of a survivor by comparing independently normalized before/after labels, because the old concrete transition relation was fully encoded first.

The existing optional singleton canonicalization adds only the positive requirements for exact keys 0 and 1, i.e. opposite homes of the same residue, at positions 0 and 1. The position-permutation argument remains valid under rank coupling because physical permutation commutes with residue normalization. No new one-layout-per-keyset restriction appears.

## 3. Positive checking covers all finite embeddings

`verify_rank` checks key bounds, exact-key distinctness, canonical normalization, shape uniqueness, and uniqueness of visible normalized projections. It then enumerates all concrete states on the finite alphabet `[m]` and retains exactly those whose normalized shape was selected.

A normalized shape using `r` distinct ranks has exactly `binomial(m,r)` increasing embeddings into `[m]`. The checker counts each shape's lifted occurrences and requires that exact number. For the bounded model, `r<=m<=4`, so the small arithmetic is exact. The concrete enumerator assigns each position one empty or one unused exact key and produces each valid array once; a lifted state with that normalization is precisely an increasing embedding of the shape.

The final call `verify(m,m,moves,&lifted)` checks the empty state, decoder uniqueness, and every legal concrete insertion/deletion. That checker groups targets by exact keyset and compares actual positions of surviving exact keys. It does not call the successor generator or the CNF constructor.

Thus a positive certificate covers all finite embeddings and all finite operation contexts, not only a convenient canonical representative. Combined with the bridge theorem, this supplies the intended sufficient evidence for a uniform rank-equivariant family.

The normalization helper and concrete state enumerator are shared with encoding-related code, so this is not a fully separate implementation of every primitive. Their short definitions were inspected directly here, and the independent mathematical audit separately enumerated rank classes and union-normalized operation types. The closure criterion itself is independently evaluated through keysets and positions.

## 4. Scope and parameter dispatch

Both search/export and certificate-check paths enforce `u=m` for rank mode, as well as the bounded `m,u,d` domain. The CLI uses explicit `rank-` modes; the JSON model stores `uniform_rank_equivariant` versus `finite_alphabet`.

`certificate_scope` accepts only these recognized strings, with a missing field treated as the historical finite scope. Unknown or wrongly typed values fail. The positive and negative accepted classifications are distinct for rank versus unrestricted finite certificates. A recognized representation field with the wrong classification does not dispatch to an accepted verifier.

A positive rank certificate is sent to `verify_rank`; a finite one is sent to `verify`. A negative rank certificate reconstructs `rank_encode`, while a finite negative reconstructs `encode`, with the declared dimensions, move bound, and singleton setting. Thus a proof is checked against the intended model rather than a shared unscoped CNF.

The inherited proof checker preloads the reconstructed input before enabling proof-phase checks, rejects new input axioms and nonempty assumptions during the proof phase, and requires a checked contradiction. The diff leaves this input-binding logic unchanged. The no-proof witness mode continues to label a solver's UNSAT report as no accepted mathematical verdict.

For a positive witness, the substantive claim is existence of the checked closed representation family. The optional singleton flag in historical metadata is not separately demanded by the positive checker; omitting that convenience from an otherwise valid closed family does not weaken the asserted feasibility result, because singleton canonicalization is a proved feasibility-preserving symmetry. No issue was found for the stated certificate classification.

## 5. Limits and disposition

The mathematical scope remains the uniformly rank-equivariant inductive family specified in the bridge. An eventual rank UNSAT certificate would not be an unrestricted contextual-decoder lower bound. An eventual rank SAT witness would still require extraction and a cost analysis before any storage-engine conclusion.

The review found no need to modify the prototype before its separately planned preflight and frozen experiment. No code was changed by this reviewer and no new search was started.
