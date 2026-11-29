# Scratch rank-coupled finite prototype

Prepared 2026-11-29 UTC. **No four-slot rank SAT search has been run.** This is a standalone scratch copy for parent integration, review and checkpointing. It does not alter the repository's tracked files or production engine.

## Contents and model

`src/origin.rs` preserves the original finite model and introduces `rank-solve`, `rank-witness`, and `rank-cnf`. The new modes retain the argument structure:

```text
origin rank-cnf     m u moves output.cnf  [canonical]
origin rank-witness m u moves output.json [canonical]
origin rank-solve   m u moves output.json [canonical]
origin check result.json
```

Rank modes require `u=m`, `2<=m<=4`, and `moves<=1`. `rank-solve` produces native Varisat negative proofs, with the already reviewed frozen-input-axiom checker. `rank-witness` accepts a complete independently checked positive witness but labels an unproved negative solver response as no verdict. `rank-cnf` only exports the deterministic formula and never starts a solver.

The original model is unchanged. Rank coupling is implemented solely by replacing every original finite state's Boolean variable with the variable for its exact rank-normalized layout, preserving homes, empties and physical positions. Every original concrete clause is retained in its original order, including duplicate clauses. No quotient transition generator was introduced. In particular, survivor identity and move counting are determined in concrete labels before normalization.

The mathematical interpretation is **uniformly rank-equivariant inductive representation families**, rather than arbitrary numerical-label or history-dependent decoders. The proof and independent theory review are in sibling files `rank-equivariant-bridge.md` and `rank-model-independent-review.md`.

## Positive and negative scope gates

Rank certificates explicitly declare `model.representation = "uniform_rank_equivariant"`. Original certificates declare `finite_alphabet`; historical original certificates without that field remain supported.

Positive rank classification is `rank_equivariant_feasible_witness_verified`. Verification first checks canonical normalization, key validity and normalized decoder uniqueness. It then expands selected shapes to every concrete embedding in `[m]`, checks the exact binomial embedding count of each shape, and calls the original independent keyset/position closure checker on that complete family. The positive checker does not use the successor or CNF generator.

Negative rank classification is `rank_equivariant_unsat_with_checked_proof`. Checking reconstructs the rank CNF, loads its expected input axioms, freezes the proof input phase and requires a checked contradiction. Rank and original classifications are disjoint. A scope/class mismatch is rejected before proof loading. Unknown representation values are rejected.

The finite-to-arbitrary-universe implication is a mathematical consequence of the proved local-context bridge. The executable does not claim to be a formal proof assistant. The solver/checker and their unsafe transitive dependencies remain part of the explicitly disclosed research trusted base; this crate's Rust source forbids unsafe code.

## Validation completed

Rust 1.100.0, Edition 2024 were used. `Cargo.lock` is byte-identical to the parent's lockfile. The scratch manifest drops only the unrelated `moment-audit` binary entry; dependencies are unchanged. Parent integration needs the reviewed source change, not removal of the original repository's other binary entry.

The following recorded commands passed:

```text
cargo +1.100.0 test --locked --offline --bin origin
cargo +1.100.0 clippy --locked --offline --bin origin --all-targets -- -D warnings
cargo +1.100.0 build --locked --offline --release --bin origin
python3 validation/review_rank_controls.py
```

Seven Rust tests passed, including the original five proof/model tests and two additional scope/normalization tests. Thirteen CLI and export controls passed. The tests cover original positive preservation, checked tiny rank UNSAT, rejection of unsupported negative output, rank/original certificate scope mismatches, nonclosed normalized families, invalid alphabet bounds, and deterministic full formula exports.

The tiny rank negative instance `(m,u,d)=(2,2,0)` has a 183-byte checked proof with 112 processed checker steps. It is also consistent with the elementary obstruction that four home vectors on two distinct residues cannot fit into the two full-table visible permutations. No positive full-rank anchor is claimed.

For `(m,u,d)=(4,4,1)` with canonical singleton constraints:

| Formula | Variables | Clauses | Bytes |
| --- | ---: | ---: | ---: |
| Original concrete | 3,393 | 31,579 | 758,102 |
| Rank quotient | 1,053 | 31,579 | 643,942 |

The control script independently reconstructs original concrete variable ordering with a Cartesian-product enumerator, maps every literal through an independently written rank normalizer, and compares all **31,579** exported clauses in order, including literal polarity and order. The unchanged original export retains its previously reviewed SHA-256. Repeated rank exports are byte-identical.

A separate sibling script, `rank-model-review-work/enumerate_rank_contexts.py`, establishes that all 20,424 concrete update obligations cover exactly the same 7,034 distinct normalized operation contexts as a direct all-gap generator. Those are exhaustive finite enumeration checks, without a SAT search or performance conclusion.

## Evidence and identity

`READY_MANIFEST.json` records source, binary and formula identities plus build commands. `prebuild-source-manifest.json` records the prebuild source and Rust version. `origin-before-rank.rs` is the exact copied baseline. `validation/` contains raw build logs, tiny proof/result fixtures, rejected scope fixtures, both full formula exports, the independent control program and its JSON results.

Reviewed source SHA-256:

```text
207a2c60441d79f5b52b3ddbcbb864a6e80cf6e579f6c9421d24225cfb6c59ca
```

Compiled scratch release binary SHA-256:

```text
6757703c1ee22edad27ed9e12a699f74f749a318c6e28af121a7e88cf26d08e4
```

Rank CNF SHA-256:

```text
1755edca6b0c1a484f74c2656c79737be251985ae9188923569eb627b9cd7353
```

A parent rebuild from another filesystem path may have a different executable hash. Record that build and compare the exported CNF before the checkpoint. Keep the source, model kind, parameters, exact formula and executable fixed during the declared experiment. No runner or research-branch mutation was made by this agent.

## Remaining prelaunch step

Independent read-only source review is complete in `../rank-origin-code-review.md`, with no blocking issue found at the source hash above. Integrate the source if accepted, preserve source/build/CNF/review evidence in a checkpoint and then have the parent launch the single declared rank experiment. This artifact does not authorize a merge or conclude the research.
