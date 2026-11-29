# Contingency analysis after native-proof size limits

Date: 2026-11-29 UTC. Scope: the frozen rank model, the final 145 redundant cuts, exact installed Varisat 0.2.2 source, and already generated proof fragments. No new four-slot SAT solve, dependency change, or tracked-file mutation was performed. No speedup or eventual feasibility result is claimed.

## Current disposition

After this contingency analysis, the research lead supplied a new homogeneous-core theorem and selected a theorem-based finite case split for review. The compact witness-only experiment below is therefore **on hold, not the active next action**. No compact run was implemented or launched. The source and equivalence findings remain preserved as contingency evidence.

## Contingency recommendation

The strongest next bounded experiment would be **one witness-only run on the exactly deduplicated rank formula with the final 145 cuts**, after a separate source/input checkpoint. This is justified by verified equality of the constraint set and by measured proof-format overhead. It would be the first witness-only experiment on this compact rank formula; the earlier proofless run used the unrestricted concrete model, while the rank runs stopped after roughly four seconds at the native proof output limit.

Such a run would accept only a complete normalized witness that passes the existing independent full-embedding checker. Solver false, timeout, or error would still give no mathematical verdict. This recommendation does not assert that compacting the input will make the solver finish or that a witness exists. It avoids another experiment whose primary known bottleneck is writing an unbounded native proof stream into the same 32 MiB cap.

For a future negative-proof experiment, BinaryDrat or a different streaming certificate architecture is supported by the installed solver, but a separately validated, frozen-input checker and retained evidence would be needed. Switching proof formats alone is not enough to justify another open run. The syntactic measurements below show substantial space savings for a captured prefix, not a bound on the eventual certificate size.

## 1. Exact formula reduction, with independent semantic enumeration

A direct, independent Python enumerator was implemented in `rank-contingency-analysis-work/direct_rank_enumerator.py`. It enumerates canonical normalized arrays directly, without retaining all concrete finite-label embeddings. For each array it constructs all legal normalized operations:

- deletion of every present exact `(rank,home)` identity;
- insertion of a missing home of an existing residue;
- insertion of either home in every one of the `r+1` fresh-residue gaps.

Fresh insertion first shifts the old ranks into a common union alphabet. For each target normalized keyset, the enumerator lifts every candidate target array back into that same union alphabet and compares the actual positions of surviving exact identities. It normalizes only for state-variable lookup. Thus it does not commit the previously identified error of comparing independently renumbered before/after identities.

Decoder exclusions are generated directly for each normalized visible pattern. The same empty and singleton canonical units are included. This generates 1,053 variables, 4,822 decoder-exclusion clauses, 7,034 operation-context clauses and three units: **11,859 clauses before duplicate removal**.

The resulting clause set was compared literally, with variable identity and sign preserved, against the frozen original rank export. The sets are **exactly equal**, not merely equal in size or judged equisatisfiable by a solver. There are 32 repeated clauses even among the direct abstract operation contexts, because different requests can sometimes have the same eligible normalized successor set.

| Formula representation | Clause occurrences | Different clauses | Literal occurrences |
| --- | ---: | ---: | ---: |
| Concrete-derived base rank formula | 31,579 | 11,827 | 142,251 |
| Direct normalized-context formula | 11,859 | 11,827 | 48,569 |
| Deduplicated base rank formula | 11,827 | 11,827 | 48,345 |
| Original final-cut formula | 31,724 | 11,971 | 145,512 |
| Deduplicated final-cut formula | 11,971 | 11,971 | 51,605 |

There are no duplicate literals within individual base clauses and no tautological base clauses. The reduction here removes whole duplicate clauses. The final-cut formula has one additional duplicate because its empty-keyset coverage clause repeats the existing empty unit.

The diagnostic canonically sorted deduplicated final formula is 240,813 bytes, compared with 657,130 bytes before deduplication. Its SHA-256 is:

```text
3415ee3a4f2fc103e01da9b0cd1cef79e98917f9f0dd75b5a284743378f6ee6d
```

The original final formula hash remains:

```text
569f3586bb9d06a57863c3b9aba9e6e058f3419dd0206be9bd19c073357eee68
```

This diagnostic file is not a launched or preregistered search. A production research implementation could use the minimal change of deduplicating the already reviewed `rank_cuts_encode` output, with a deterministic clause order, while retaining the direct enumerator as an independent checker. Replacing the Rust transition generator is unnecessary for the next experiment.

Clause reordering and removal of duplicates can alter search heuristics even when the Boolean function is identical. No assertion about search trajectories, runtime, or proof size follows from the static reduction. A source manifest must state the chosen canonicalization/order and bind the actual exported bytes before a run.

### Compact independent witness checking is possible

The same direct enumerator provides a compact verification route: validate selected normalized layouts and decoder uniqueness, then require a selected eligible target for every selected shape and every union-normalized operation context. No duplicate concrete clauses need be retained. The local alphabet theorem and the exact clause-set comparison justify that route for the frozen case.

The existing all-embedding positive checker should remain the acceptance gate for now. A future positive result can be checked by both methods. This would provide two differently organized evaluations of the same closed-family condition; neither method needs to trust a solver's SAT assertion.

## 2. What Varisat does with duplicate clauses

The exact installed source was inspected, rather than inferring behavior from the API:

- `load.rs::load_clause` sorts and deduplicates **literals within a clause**, discards tautologies, handles assignments, and dispatches the resulting clause. It does not check whether an identical whole clause already exists. [S1]
- `binary.rs::add_binary_clause` appends implications to the two literal adjacency vectors and increments a count. It does not remove duplicate binary clauses at insertion. [S2]
- `clause/db.rs::add_clause` allocates a new long clause, creates its watches and appends its reference to the clause lists. It likewise does not merge equal long clauses at insertion. [S3]

Removing exact duplicate input clauses therefore avoids redundant stored clause occurrences in this loading path. That is a code-supported structural observation. It is not evidence of a proportional runtime gain: propagation, conflict selection, simplification, learnt clauses and heuristic ordering can change nonlinearly.

An important qualification is that native proof output does **not** simply contain a copy of every initial input clause. `proof.rs::add_clause` handles initial clauses without serializing `AddClause`; later incremental additions use that proof step. Initial simplification can still emit other steps. [S4] Consequently the 32 MiB failures cannot be attributed directly to the input DIMACS having repeated lines.

## 3. Syntactic profile of the existing proof fragments

`profile_native_proofs.py` implements only the documented native binary framing and variable-length integer decoding from the installed source. It does not perform logical proof checking. Integer round trips and an already checked tiny completed native proof exercise framing, including the terminal marker. Both large inputs were read from their preserved artifacts, decompressed if needed, and matched to the recorded original raw SHA-256.

| Captured run | Complete parsed records | Declared AtClause records | Hash payload bytes | Hash share of parsed bytes | BinaryDrat projection of the same complete records |
| --- | ---: | ---: | ---: | ---: | ---: |
| Base rank | 245,822 | 137,719 | 22,214,723 | 66.21% | 11,190,593 bytes |
| Rank plus final 145 cuts | 248,530 | 139,460 | 22,112,402 | 65.90% | 11,291,680 bytes |

Each captured raw stream is 33,554,432 bytes. The base fragment ends with an unparsed 185-byte partial record; the final-cut fragment has a 10-byte partial record. Neither contains a parsed End marker or a declared empty AtClause. Neither contains an initial `AddClause` event. Both change their hash-bit setting from 32 to 34 during the observed prefix.

The raw proof hashes are:

```text
base rank: eae36581b389612c51154f42f69c30fcaf988314371a600d861f511a4f642ad2
final cuts: 01710c7b80f53bae01219e78e5a78de06302add7e27f096112b845ac3fedb838
```

The projection is computed from the same parsed events using the installed BinaryDrat serializer's literal and deletion encoding, omitting native propagation hashes and variable bookkeeping. It is **not** an actual BinaryDrat solver run, not a validated DRAT proof, and not a prediction of the bytes generated by a different run. It quantifies where the captured native bytes went. No interpretation of solver progress or distance to a verdict is justified by these counts.

## 4. Existing proof-format and streaming capabilities

Varisat 0.2.2 already exposes `ProofFormat::Varisat`, `ProofFormat::Drat`, and `ProofFormat::BinaryDrat`. Its DRAT writer emits added clauses from AtClause events, unit clauses, and deletions; it omits the native propagation-hash lists, variable names, model records and End marker. It rejects incremental input additions and assumption steps in that format. The present static experiment does not require those features, but a future wrapper must not accidentally introduce them. [S4,S5]

Native mode requests clause hashes and writes a dynamically selected hash width. Disabling native output can change proof-related work, so the prefix projection cannot be promoted to a timing claim or an exact forecast of a future event sequence. The installed format choices require no dependency change, but a new verification path would still be research work.

### BinaryDrat is a potential persistent-certificate route

The installed writer emits AtClause/unit consequences rather than introducing a new arbitrary input-axiom event into the DRAT stream. A candidate checker could preload the exact frozen CNF and independently verify every added clause by RUP; deletion steps can be honored or ignored with a sound monotone-clause interpretation. Keeping deleted clauses is logically sound because they remain input clauses or already proved consequences, though it may greatly increase memory and checking cost. Acceptance must require an actually checked empty clause.

This would need its own parser and incremental checker review, foreign-input tests, truncation tests, model/scope binding, and resource accounting. The current small RUP sidecar checker is not yet an efficient or validated checker for hundreds of thousands of dynamically added clauses. The existing native checker cannot simply be told that a BinaryDrat file is a native proof. A smaller serialization alone is not an accepted negative certificate.

### Streaming and live checking exist, with qualifications

`Solver::write_proof` accepts an arbitrary `io::Write` target, so the existing API can target a pipe, wrapper or compressor rather than only a file. `Solver::enable_self_checking` and `Solver::add_proof_processor` also exist and must be called before clauses are added. The latter implicitly enables checking. [S6]

Live checking can diagnose a run and can avoid retaining the native serialization, but it does not by itself preserve an independently replayable certificate. In addition, the internal live checker receives its initial clauses through the solver's loading path. The current external checker preloads the intended formula independently. A replacement live scheme must retain that input-binding property rather than merely trusting that every initial axiom supplied internally was intended. A bounded input-membership guard, explicit variable-map handling, and a frozen phase boundary would need review.

A separately initialized checker consuming a stream can preserve fixed-input verification, but raw evidence still needs an archival plan. Compression is lossless storage engineering, not a new proof or a reduction in logical proof work. If a compressed file replaces the prior raw-file limit, the experiment must explicitly declare its compressed and uncompressed accounting; otherwise it silently changes the effective proof budget. None of these routes was implemented or launched in this analysis.

## 5. Genuinely sound symmetry, and an unsafe shortcut to reject

Three maps were checked as literal permutations preserving the **entire** final augmented clause set, including the singleton canonical units:

1. Swap physical positions 2 and 3.
2. Complement every home bit while swapping physical positions 0 and 1.
3. Reverse the order of the currently used residue ranks in every exact normalized state.

The generated group has eight elements. The source code and results are `check_clause_automorphisms.py` and `automorphism-checks.json`. These checks preserve the variable count, key identities under the stated relabeling, clause signs, all operation constraints, the cuts and the existing canonical units.

One may choose the lexicographically first **whole Boolean assignment** in each finite group orbit without losing satisfiability. That would require a correctly encoded lex-leader relation and a separate explanation connecting an eventual restricted UNSAT proof to the original formula. Such constraints preserve existence but are not generally logical consequences of the base CNF, unlike the 145 RUP cuts. They were not implemented here.

It is not valid to replace this by `A_s = A_g(s)` for every symmetry image. A symmetric problem need not have a symmetry-invariant solution; even the two-variable exactly-one formula has swap symmetry and no equal-variable solution. That equality would require the selected representation family itself to be invariant and can destroy legitimate models.

Likewise, one cannot independently fix an arbitrary full layout to an identity permutation while also retaining previously chosen singleton-position units without proving that the combined conditions meet every solution orbit. The residual eight-element subgroup avoids that unsupported simultaneous-fixing assumption. Its orbit count gives no runtime factor: SAT search is not uniform enumeration of whole assignments.

## 6. Support extraction and minimum closed families

A sound constructive reduction exists **after a valid family is known**. For each selected normalized state and each union-normalized legal request context, choose one selected eligible successor. Starting from empty, take the least set of normalized shapes reachable under all legal request contexts using that fixed policy.

This reachable set is a subset of the original selected family. Appending any legal context to a reaching sequence reaches its chosen successor, so the set is closed. Decoder uniqueness is inherited. The same union-context lifting argument makes it a rank-equivariant family over arbitrary ordered residue universes.

To retain the current singleton canonical units, choose the required home-0/position-0 and home-1/position-1 successors for the corresponding two insertion contexts at empty. Both are eligible with zero survivor moves and present in the original satisfying family. Thus this particular canonicalization can be preserved during extraction.

This proves existence of a reachable closed subfamily. It does not prove that there is one layout per logical keyset, that the extracted family has globally minimum size, or that the update graph is acyclic. Insert/delete cycles are expected. Greedy deletion of one state at a time can also get stuck because several mutually supporting unreachable states might need to be removed together. A policy reachability pass removes such unreachable components, but different policy choices can lead to different support sizes.

One could encode rooted reachability with auxiliary policy edges and a spanning-tree depth certificate, but that adds constraints and variables and has no demonstrated benefit here. Requiring all selected states to have a predecessor alone does not eliminate disconnected cycles. Requiring every transition edge to increase a rank would incorrectly rule out legitimate update cycles. Requiring every eligible successor, rather than at least one, would replace the existential update choice by a stronger and unjustified condition.

The most useful immediate role for support extraction is reducing and explaining a future positive certificate. It is not a basis for imposing an unproved size bound during the next search.

## 7. Decision boundary for further work

A single compact rank witness-only run would have a clear scientific acceptance rule and materially different resource behavior from the capped native-proof experiments. The required preflight is limited: deterministic exact-clause deduplication, full set-identity evidence against the frozen final formula, explicit encoding metadata, exported CNF/hash, unchanged positive full-lift verification, and a source/build checkpoint. No symmetry constraints, extra cut families, cardinality bounds or new solver should be mixed into that experiment.

If it produces a witness, replay it with both the retained concrete-lift checker and the independent normalized-context checker, then extract a reachable support if useful. Only then can one study algorithmic realizability and cost. If it produces only solver false or times out, record no verdict and preserve the data. The present analysis does not recommend an unbounded sequence of retries.

For a later negative-proof path, the measured native hint overhead motivates a deliberate BinaryDrat or streamed-certificate design with its own validation gates. It does not justify another unchanged 32 MiB native run, nor a claim that a smaller serialization will necessarily finish within the available budget.

## Evidence index

All analysis artifacts are outside tracked repository paths in `rank-contingency-analysis-work/`:

- `direct_rank_enumerator.py` and `direct-enumerator-results.json`: independent normalized context generation and exact base clause-set equality.
- `direct-deduplicated-rank.cnf`: diagnostic 11,827-clause base formula.
- `deduplicated-final-cuts.cnf` and `deduplicated-final-summary.json`: diagnostic 11,971-clause augmented formula and identity.
- `check_clause_automorphisms.py` and `automorphism-checks.json`: the verified eight-element residual symmetry group.
- `profile_native_proofs.py` and `native-proof-profile.json`: byte-level syntactic profiles, complete records and truncation details, with source-file hashes.

The formal-math reviewer independently confirmed the reachable-policy subfamily argument and the distinction between whole-family orbit selection and invariance constraints. No new SAT solve or negative-proof validity claim is part of this evidence.

## Primary source provenance

All source facts above are from the exact installed crates under `/home/agent/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/`. The relevant files and hashes are listed below. These are local primary implementation sources, not summaries or assumptions about another solver release.

| Ref | Crate-relative file | SHA-256 |
| --- | --- | --- |
| S4 | `varisat-0.2.2/src/proof.rs` | `06a5fcbe4c799a5882adeb250f97bcdfad832d6d7a041503cd89865727ad0513` |
| S5 | `varisat-0.2.2/src/proof/drat.rs` | `c27f66a4bb27046bb152adbcd08cd555411623f524876763d8265dce5d8404c3` |
| S1 | `varisat-0.2.2/src/load.rs` | `a78e4a9bc0806407ef1d47ab1089cb005749d743e7dbea7950983e710eb89ffe` |
| S2 | `varisat-0.2.2/src/binary.rs` | `5d9ad1e92799338d770389dfd0b48118f4ecfc559bd13e98c19c22d0b662e243` |
| S3 | `varisat-0.2.2/src/clause/db.rs` | `58d50caa94db1015f83674bf2426438d87f799231cc85a77749ee3420a5730f3` |
| S6 | `varisat-0.2.2/src/solver.rs` | `4b975f617e21b4fbf5aea47757c3f01ed38fc05d2fc8de61973da60a8bbcefd4` |
| S7 | `varisat-internal-proof-0.2.2/src/binary_format.rs` | `76ff2dced33a22925107c91730bd19df8a58621519b9a5348fd85061c299677b` |
| S8 | `varisat-internal-proof-0.2.2/src/vli_enc.rs` | `23b3d52aa89623a3f4ede0a2bda39d6cf2b8ced5e73c3355b67ec33ff4842750` |


## CP13 integration and superseded next-step recommendation

The compact witness-only experiment recommended above was not implemented or run.
New independently reviewed homogeneous-core theorems now take priority; see
HOMOGENEOUS_OBSTRUCTION.md and HOMOGENEOUS_REVIEW.md. Exact direct-context
enumeration and proof-byte diagnostics remain valid observations. No further
solve is declared at CP13. Own scripts/formulas/raw summaries are losslessly
preserved in reviews/search-diagnostics/diagnostics.tar.xz with per-member hashes.
