# Checkpoint journal

## C0 — mandate, frozen baseline and initial environment

2026-11-29. Created Issue #19 and local isolated branch from `306d40af3cbf2fa591ddc7735064078ce2000903`. Read baseline semantic/design records and first-round issue summaries. No other round-two issue body, PR or candidate was read; only issue titles were filtered to identify first-round sources.

Initial probe: `rustc`, `cargo`, `rustup`, `lean`, `lake`, `perf`, `numactl`, `valkey-server` and `redis-server` absent from PATH. `git`, `gh`, `curl` and `taskset` are present. Process CPU affinity is 0–8; `lscpu` fails because `/sys/devices/system/cpu/possible` is absent. `/proc/sys/kernel/perf_event_paranoid` is 2. No exclusive physical-CPU ownership is demonstrated.

Original Rust release source: https://doc.rust-lang.org/releases.html lists version 1.100.0 dated 2026-11-12. Downloads of https://static.rust-lang.org/dist/channel-rust-1.100.0.toml and https://sh.rustup.rs succeeded. Downloading metadata is not compiler validation. Installation is next, after publishing this checkpoint.

Next discriminator: establish an actual exact compiler and accessible measurement environment, read first-round proofs/failures, and verify new mathematical constructions before selecting experiments.

## C1 — first-round failures, exact compiler, hardware admission

The official toolchain now executes as Rust 1.100.0, commit `0ef1bc386059596dada8fb65b50425aab2ea637a`, LLVM 23.1.5. The unchanged baseline passed 43 runtime tests and 2 doctests. See `FIRST_ROUND.md` for the frozen first-round reports/proofs read and their consequences; no other second-round candidates were inspected.

Hardware admission failed: physical topology/reservation is not exposed, `lscpu` cannot enumerate its required sysfs data, and a user-only hardware-cycle `perf_event_open` returned -1/errno 2. This is the observed result, not an inferred permission diagnosis. `evidence/environment.json` preserves the probe. No formal hardware benchmark can be claimed on this host. Continue mathematical derivation, safe execution, exact operation counts and clearly labeled exploratory timing; a dedicated verified host remains an external requirement.

Initial shell push failed for absent credentials. The authorized GitHub Git-data connector published content-equivalent checkpoint `60354bba7d865a87e31991e581ca2ae306f295d5`; Issue #19 was corrected to that actual SHA. `PUBLISH.md` is the recovery procedure.

Next discriminator: derive and implement the finite RIR identity from the new GIR/ETH construction, measure explicit dynamic fanout, and test whether compression or lazy maintenance removes cost or only moves it. No whole-engine comparison is admissible until a candidate preserves the complete contract.

## C2 — original sources, scoped model and executable candidate source

Three literature work packages are complete in `sources/`: complexity/ETH/SAT/algebra, all-seven Millennium status and selected mathematical constructions, and dynamic-data-structure/linear-circuit bounds. Their JSON records preserve original URLs, inspected sections, fixed source identities and unverified dependencies. Source inspection is not local rebuilding of large Lean closures. Sharper manuscripts, formal endpoints, independent assessments and administrative prize status are kept separate.

`MODEL.md` derives the finite RIR identity, exact eager dynamic costs, a one-hint-update characterization, and lazy correction. The one-hint lemma has an independent preliminary review; the full review and finite certificate are in progress. It explicitly reduces to established parity clique-cover/index-coding constructions, with no originality claim. A direct point read already uses one word in the resolved-index model.

Safe Rust source for eager, complementary parity and bounded lazy candidates is saved under `prototype/`. It is an unvalidated research source freeze at this checkpoint, not accepted code. It forbids unsafe, uses Edition 2024/Rust 1.100, and declares fixed scalar/sequential scope. Independent Python verification, exact finite partitions and a separate H=5/column-weight<=2 search are next; save the search script before its bounded execution. The two-hint search may return no decision and must not manufacture an impossibility result.

Next exact commands: format and test `prototype/Cargo.toml` with `cargo +1.100.0`; independently check coefficients/partitions; record all failures and fixes. Only after correctness and a published measurement driver may exploratory timing begin.

## C3 — executable identity validated; sparse search prepared, not run

The formatted safe prototype passed seven Rust tests under exact 1.100.0 with the unchanged Nazo baseline linked as an optional control. Tests check all small basis vectors, an independent integer-binomial parity oracle, mutable eager/lazy/parity histories, support sizes and forbidden-address exclusion, the six-group witness, and two retained incorrect-publication/stale-hint counterexamples. No hardware timing has run.

`scripts/search_sparse_code.py` and `SPARSE-SEARCH.md` now specify H=5, maximum column weight 2 for k=3,d=1. The necessary/sufficient GF(2) recovery constraints, safe row-permutation symmetry and independent witness checker are saved. Z3 5.4.1.0 was installed normally; no solver call has occurred at this preparation checkpoint.

After publishing, run exactly one bounded solve:

    python research/round2-complexity/scripts/search_sparse_code.py solve --timeout-ms 30000 --seed 0

The script writes a prepared record including the complete SMT2 before calling Z3. Retain SAT/UNSAT/unknown as observed; only a checked witness establishes existence, and an unverified solver UNSAT is not a new mathematical proof. On interruption, inspect `evidence/sparse-code.json` rather than rerunning blindly. Separate independent coefficient/partition checks and proof review remain in progress.

## C4 — independent mathematical verification and a preserved solver negative

`REVIEW-MODEL.md` and `REVIEW-LOCALITY.md` independently accept the restricted proofs. One checker verifies 338,396 basis coefficients per identity (integer, XOR and lazy correction), 184,820 one-hint matrices and 2,217,840 query rank checks. Five finite partition optima are 1,3,1,6,10 for (k,d)=(2,0),(2,1),(3,0),(3,1),(3,2). A separate implementation rules out five groups at (3,1) with 43 exhaustive nodes and supplies both a six-color witness and a short three-case combinatorial proof. These outcomes are preserved completely in compact JSON.

Novelty review found the exact graph-coloring and matching-parity cases in established index-coding/constant-weight-code literature. These are verified calibrations and restricted deductions, not original algorithm discoveries. The reviews also preserve the mixed data/parity publication counterexample.

The single checkpointed H=5/column-weight<=2 solve returned **UNSAT in 26.287869596 seconds**, Z3 5.4.1, seed 0, timeout 30000 ms. Complete SMT2 and statistics are in `evidence/sparse-code.json`; no independent UNSAT proof certificate has been checked. Therefore this remains a solver-reported negative, not an accepted impossibility theorem. No second solve ran.

All finite mathematical computations have stopped. The next step is independent Rust/measurement review. Before any timing, publish the corrected sampling/failure-recording driver and its runbook. Formal hardware admission remains failed.

## C5 — reviewed measurement source freeze, before execution

The independent implementation/methodology review found and fixed fixed-phase sampling that could alias lazy flushes, failure paths that lost the current row, missing raw latency samples, and incomplete build provenance. `REVIEW-CODE.md` records the final reviewed hashes and 18 mocked failure/success paths. No real screen process was used by those mocks. Rust formatting, Clippy with warnings denied, and Python syntax checks pass; the seven component tests also passed in review.

`prototype/src/bin/screen.rs`, `scripts/build_screen.py`, `scripts/run_screen.py` and `RUNBOOK.md` now define the frozen matrix. A separate SplitMix sampling stream selects one random offset in each 32-operation block. All sample pairs are losslessly retained with checksums. Final drain is included in the primary denominator. Compiler/source/binary identities must match, existing evidence cannot be overwritten by the runner, and every row/sample is flushed and synced before continuing. Whole-child CPU times are explicitly not hot-path CPU costs.

After this checkpoint is published, run the two exact build/screen commands in `RESUME.md` in sequence, at the same HEAD. Expected output: `evidence/build-screen.json`, `screen.manifest.json`, 228 lines in `screen.jsonl`, and 228 corresponding records in `screen.samples.jsonl`. Stop on the first failed command, identity check, child exit, parse or cross-backend mismatch and preserve all evidence. No other local computation in this investigation may overlap the screen. The host is shared and remains inadmissible for formal hardware claims.

The screen's semantic scope is sequential fixed-slot u64 reads/XOR updates. Direct array and known pair/group parity are mandatory controls; the unchanged Nazo path is contextual only. There is no full-engine Valkey/Kevy comparison or general speedup claim. After execution, independently reconstruct every trace and sample plan, check counts and quantiles, summarize all rows, and publish the evidence and candidate dispositions.

## C6 — the single declared exploratory matrix completed; raw evidence

The controlled build and screen ran at the published C5 source HEAD `3f6ebc0462f7226d4aa4c60ae2fca5e7c7d98e3b`, with no source change between them. The actual binary SHA256 is `2d47079ad6d2d51b31da7f7aed17a71f7220f9d1f90b56f96301bc601a62cf7e`. Build command, exact compiler, source/lock hashes and build output are preserved in `evidence/build-screen.json`.

The one run began at 2026-11-29T01:52:49Z and ended at 01:52:52Z. All 228 child processes completed, with matching cross-backend read/final digests and exact per-slot final-state assertions. Every row and all 933,888 sampled operation latencies are retained in the result and lossless sample JSONL files. There was no retry, removed outlier, or concurrent local test/search in this investigation during the screen. Shared-host interference remains uncontrolled. These are instrumented, warmed, tiny sequential kernels, not a formal hardware benchmark.

This checkpoint preserves raw evidence before further work. No timing conclusion is accepted yet. Next prepare and publish an independent validator that reconstructs all traces, sample positions, nearest-rank quantiles, flush and hint counts; then execute it and compare all summaries. The mathematical follow-up is a possible graphic interpretation of column-weight-two codes; it may remain unresolved. Two distinct mathematical transfer directions will also receive a scoped feasibility review. No new solver or timing run is planned.

## C7 — recovered exact remote state; scientific maturity and accounting corrections

2026-11-29, continuation. Git remote and Issue #19 both identify C6 `1b5bcdfc0eb781f31b51ea8292c8fd1b339af120`; the working checkout was clean. Read recovery, contract, journal, model, prior reviews, prototypes and evidence definitions. No other concurrent candidate was inspected. The completed 228-case matrix is not rerun. Normal shell push remains unavailable (no HTTPS credential); use the already documented GitHub connector transport.

The user clarified that early scientific discovery is judged separately from eventual engine integration. `CONTRACT.md` now explicitly preserves finite and incomplete discoveries, encourages new tools/generalizations, and forbids treating poor initial timings or one failed implementation as impossibility of a theoretical direction. This governs the continuing work and future issue dispositions.

Independent source inspection found two accounting limitations: final drain is measured but Rust destruction/allocator release is not separately timed; GroupParity construction consumes Shape even though its runtime does not retain it. The existing records cannot supply an isolated full-lifecycle teardown cost. `RECOVERY-AUDIT.md` states the correction and how to summarize available totals without inventing missing data.

Next source freeze: independent numerical validator reconstructing all original traces, samples, digests, quantiles and maintenance counts, followed by a single read-only validation of the retained matrix. Meanwhile derive a solver-independent graphic obstruction and inspect two independent recent constructions for new mathematical relations. Publish new finite-check source before execution. No new hardware or solver run is queued.

## C8 — independent numerical validator source freeze, before execution

`scripts/validate_screen_independent.py` and `NUMERICAL-VALIDATION.md` are prepared and source-reviewed. No full validation has executed at this checkpoint. The checker does not import the producer scripts. It derives supports with subsets/integer binomials, sampling positions from independent stratum ordinals, and lazy maintenance from write-prefix arithmetic. Root review added the group owner-table read, raw update RMWs, update support traversal, pending-log contributions, whole-child CPU scope and the distinction between retained support and actual process allocation.

After this checkpoint is pushed, execute exactly:

    python research/round2-complexity/scripts/validate_screen_independent.py

Expected output: exclusively created `evidence/numerical-validation.json`, checking 228 rows / 933,888 samples and deriving 76 three-repetition summaries. All original evidence stays unchanged. Stop on any assertion failure; preserve the failure and publish a correction before rerunning only this arithmetic validator. No `screen`, Cargo, Z3 or hardware measurement will be invoked. The output records source identity and hashes. If interrupted, inspect the output presence and last trace log, preserve any partial output, and use the documented stdout mode for read-only revalidation.

## C9 — complete independent numerical verification; no repeated experiment

The frozen checker ran once from C8 `f369a076f23ef8396a2f23d820f7a4a55403f396`, Python 3.12.14. All 228 rows and 933,888 raw samples passed. It reconstructed 36 unique traces / 4,718,592 operations, corresponding to 29,884,416 operations across retained runs; 456 distributions, 1,710 nonnull quantile/max fields and 570 null fields matched. Every digest, sample position, maintenance/log/flush count and original source hash matched. Original evidence is unchanged; no benchmark or solver ran.

`evidence/numerical-validation.json` retains every derived run ledger and all 76 three-repetition summaries. SHA256: `581d7937f080cb89182e20f0fa7ab93012a08b4f4f56a1622183da616f26e8b9`. `NUMERICAL-VALIDATION.md` reports the results and fully scoped costs. For k=3,d=1 at requested 95% reads, repetition 0 had 6,572 writes and 124,500 reads. Both eager and lazy eventually apply 26,288 hint RMWs; lazy8/lazy64 additionally scan 558,451/4,049,259 log entries. These are exact costs of the retained representations, not an impossibility claim for other mathematical relations.

Root reviewed the source, cost examples and report. Successful checking establishes evidence consistency, not new timing observations or collision-free read proofs. Isolated destruction remains unmeasured; GroupParity preparation and whole-child scope are corrected. Current hardware metrics remain exploratory. Next publish graphic certificate/search source and its separate rank-based reviewer, then produce and independently replay a finite certificate. Two constructive transfer directions continue beyond these prototype costs.

## C10 — graphic reduction and complete-certificate source freeze

`GRAPHIC-OBSTRUCTION.md` derives the general equivalence between exact recovery from weight-at-most-two columns and a bridge in the forbidden-edge multigraph. For the finite H=5 instance, four anchor columns form one of six forest types on six graph vertices, and their decoder cuts give 16 cases per forest. `REVIEW-GRAPHIC.md` independently accepts the mathematical reduction and both verification approaches. Root and the proof author also reviewed the standalone rank checker. Metadata-only schema/target checks were added before freezing.

No new search or certificate replay has run at C10. After publication, run the bounded standard-library producer:

    python research/round2-complexity/scripts/check_graphic_obstruction.py generate --seconds 120

Expected: 96 complete per-case preorder trees in `evidence/graphic-obstruction.json`, or an explicitly incomplete/witness status. Each completed case is saved before advancing. Stop at 120 seconds or one million nodes per case; never relabel timeout as impossibility. Preserve and publish incomplete state before considering any resume. The old Z3 record is not read by these programs.

If and only if a complete negative certificate is produced, replay it by both independent implementations:

    python research/round2-complexity/scripts/check_graphic_obstruction.py verify
    python research/round2-complexity/scripts/review_graphic_certificate.py

The first uses set/BFS connectivity instead of bitset production. The second imports no producer code, uses binary rank with another ground row, and checks all 1,365 four-edge subsets for six-type forest coverage. Both must consume every certified branch and reject concealed complete assignments. Partial rank-review output has `passed=false`; never call it a completed proof. These are exact finite mathematical checks, not performance experiments. New mathematical decoder/quotient work continues separately.

## C11 — complete graphic obstruction certified by two independent replays

All three exact mathematical operations ran from C10 `6e52febc2fc798e75fd3d7aa7ccc5819796b4321`. The bounded producer completed all 96 cases with 9,047 nodes and 2,582 leaves, without timeout or retry. Every preorder node is retained losslessly. Both BFS replay and the standalone GF(2)-rank replay passed every case. The rank check also examined all 1,365 four-edge subsets, finding 1,080 forests in the six representative classes with counts 30,360,360,60,180,90.

Certificate SHA256: `b2c130cf0d592993e8956036ffaf6c1937f36b9322915937ef7f54ce02dab693`.
BFS result SHA256: `b4ce5f79539132730e1e5b5221fc8ac64ad050025f645899b5d97183807fb526`.
Rank result SHA256: `3168a847655af98d7fed9929903d2171641e6af019b0323916dafc1ed0847d51`.

The reviewed reduction plus complete replay establishes nonexistence at H=5 in the fixed GF(2), column-weight-at-most-two, k=3,d=1 model. Padding and a six-color parity witness establish the exact optimum H=6. The earlier Z3 output remains an uncertified historical solver result; it was not used. This is a finite mathematical achievement, not a claim about all codes or engine performance. Updated `MODEL.md` §6 and the sparse-search entry distinguish the new proof from the old solver observation.

Next: preserve and independently review the weighted-cut optimal-decoder theorem, dynamic derivative/residual quotient constructions and zero-cross-term extensions. Record generalization problems as focused open issues, including escaping the graphic restriction. Do not rerun the certificate producer or screen merely because the session continues.

## C12 — reviewed constructive extensions and representation-specific barriers

The new mathematical package has completed independent proof review, without a solver, finite enumeration or timing run. `REVIEW-DECODING.md` accepts `GRAPHIC-DECODING.md` and `GRAPHIC-EXTENSION.md`: exact minimum charged reads for a fixed graphic encoding reduce to at most two ordinary weighted cuts; conditioning the t rows touched by all wider columns extends this to at most 2^(t+1) cuts. Both bounds cover arbitrary exact adaptive nonlinear decoders. Input parsing, forbidden/target/allowed wide-column parities, plan construction and row-basis dependence are explicit. The parameter is touched row count, not exceptional-column count or rank. These are proved algorithms, not executed planner benchmarks or newly produced flow certificates.

`NONSPARSE-NORMALIZATION.md` is independently accepted in `REVIEW-CONSTRUCTIONS.md`. Four primal/dual anchors normalize the unrestricted five-hint existence question, with seven nonzero choices for each middle column and 31 for each remaining column. A hypothetical five-hint witness must have a nongraphic column matroid. General basis changes preserve recovery but need not preserve fanout or weighted query cost. No unrestricted search has run.

`CONSTRUCTION-TRANSFER.md` and its versioned source ledger inspect shared boxes/tensor pruning in the 2026 thin-product construction and canonical recursive compressed treaps at SODA 2026. Actual formal theorem definitions for the first were inspected; no external Lean closure was rebuilt. Local deductions give exact dynamic sensitivity, invariant-coordinate rank and a sufficient residual quotient that depends on observable effects instead of history length. Table construction, adapters, basis transitions, update/query factors and disposal remain charged. Canonicalization does not remove distinctions that the permitted queries still observe.

`CONSTRUCTION-EXTENSIONS.md` adds the exact mixed-term criterion B^T A_l C=0, a maximal compatible partner kernel, a dimension-sum relation to matrix-space shrinkage, and paired subspace/tensor-rank certificates. An overlapping GF(2) update family removes one of two changing summary coordinates while retaining both queries; its p-pair extension has optimal compatible dimension sum 2p. The full-product ND calibration has a self-contained proof. A third inspected construction, ECCC TR26-100 revision 2's folded Vandermonde approach, supplies a prospective search method; none of the local lemmas depends on accepting that entire recent paper. `REVIEW-CONSTRUCTION-EXTENSIONS.md` and `REVIEW-CONSTRUCTIONS.md` independently accept these local proofs and their qualifications.

The known seven-to-six incidence quotient is credited to established index-coding structure. A stronger projection-family obstruction is proved: for each query the incidence decoder coefficient is uniquely 1_S, and these coefficients span the whole incidence row space. The additional independent proof in `REVIEW-CONSTRUCTIONS.md` §8 covers every odd k>=3, d=1: preserving all queries requires projection rank at least 2k, even with all allowed raw side information. This does not exclude different fitting matrices, nonlinear storage or general five-hint encodings. The root researcher checked this generalization directly from the target/neighbor equations and the orthogonal-complement span argument.

These frozen mathematical drafts retain their authoring-time review status so their exact inspected SHA256 identities match the review records. The completed reviews in this same checkpoint supersede those historical pending labels; a later metadata-only update can make the entry labels current. The source audit and local deductions are not a substantive originality certification. No direction is rejected on initial timing or missing engine features. Next publish a synthesis report and focused follow-up issues, preserve all recovery links, and leave Issue #19 active.

## C13 — stage synthesis and explicit follow-up research

C12 was published at `4bd1e1be346cce039443e428b448e7965cb57653` and Issue #19 was updated immediately. The completed proof drafts and their exact review hashes remain available at that immutable checkpoint. This checkpoint changes only their authoring-time pending-review labels/source review metadata; no mathematical proof text, original Rust source, experiment record or checker result is altered.

Created three open follow-up research issues under #19 on the same branch: [#22](https://github.com/nazozero/nazo-state/issues/22) for nongraphic five-hint existence, [#23](https://github.com/nazozero/nazo-state/issues/23) for exact charged decoding beyond graphic encodings, and [#24](https://github.com/nazozero/nazo-state/issues/24) for sparse residual quotients and compatible bilinear updates. Each names the established evidence, exact open discriminators, certificate requirements, maturity-appropriate acceptance criteria and inherited isolation/cost/recovery obligations. Their creation schedules no new computation.

`STAGE-REPORT.md` collects the complete numerical audit, finite certificate, constructive lemmas, counterexamples, parameterized generalizations, prior-art attribution, actual prospective migration paths and unresolved questions for later cross-direction synthesis. `RESUME.md` is consolidated so historical source-freeze instructions cannot be mistaken for current commands. It explicitly distinguishes historical successful Rust 1.100.0 tests from the current environment's absent compiler, final drain from unmeasured object destruction, and finite mathematical achievements from general engine claims.

The current evidence/mathematics stage is sufficiently supported for that synthesis. The foundational program remains ACTIVE, with no production changes, no new timing or solver run, no inspection of other concurrent candidates, and no main merge. Neither this stage report nor a conversation boundary closes Issue #19 or its follow-ups.

The final read-only integrity check compared the retained build/manifest/result/sample records, environment/baseline evidence, prototype sources/lockfiles and pinned toolchain byte-for-byte with C6. All matched; production and Rust source changes since C6 are absent. `evidence/continuation-integrity.json` retains exact file hashes and scope. Source-ledger JSON and document whitespace checks pass. This is publication integrity evidence, not a repeat of numerical validation, certificate search or hardware measurement.

The numerical-review work package independently reread the final synthesis and recovery entry and inspected only follow-up Issues #22-#24. It accepted the quantitative counts, theorem boundaries, missing-teardown qualification, historical/current toolchain distinction and recovery actions, and confirmed that all three follow-ups remain open. No checker or experiment was rerun in this final consistency review.

## C14 — #24 remote recovery and ongoing proof program

2026-11-29. GitHub ref, Issue #19 and the clean cloned checkout agreed on C13
`2b4febf6b64767eca4e4682d3c9323e07433247f`. Issue #24 had no intervening
checkpoint. Published recovery plan `874867a576e14aadf379306e646221262e107b59`
on the same research branch and updated both issues. #22/#23, all old timing
records and the graphic producer remain unchanged. No contemporaneous other
track was inspected. Internal independent researchers split future semantics,
sparse compatible constructions and exact transition bounds within #24.

## C15 — new theory and two witness modules, before correctness execution

The written package now includes a future-observation closure and exact
bilinear future signature, a derivative matrix invariant over compatible
two-factor orbits, finite-field behavior counts, exact raw supplementation
and membership costs, and two parameterized positive constructions. The
square-zero cyclic split retains complete raw state while charging current
disagreement support. The connected torus frame retains all edge values and
translated correlations, with sparse compatible generators, arbitrary-edge
fallback and explicitly charged local frame transfers. The projective-direction
neighbor theorem gives a matching one-cell-update storage bound, including
nonlinear and noncanonical encodings in the stated fixed-field-cell model.

The local algebra and proofs are self-contained; their known polynomial,
observability, finite-difference, chain-complex and coding antecedents are
credited. No worldwide originality certification, engine claim or hardware
result is asserted. Independent review found and corrected zero-delta wording,
accumulator-operation accounting, value-dependent transform storage and
initialization costs for repeated sparse input entries. The carry and
nonzero-topological-background counterexamples remain explicit.

Exact Rust 1.100.0 was installed from the official distribution and executed
with compiler commit `0ef1bc386059596dada8fb65b50425aab2ea637a`, LLVM 23.1.5.
The new dependency-free Edition 2024 crate forbids unsafe code. Root statically
reviewed both modules and the independent transition checker; formatting and
Python syntax checks passed. No candidate tests or mathematical checkers have
yet been executed at this checkpoint.

After this checkpoint is published, run `issue24/scripts/run_checks.py` exactly
as recorded in `issue24/VALIDATION.md`. Each command has a 60-second bound.
The driver verifies source bytes against HEAD, uses the exact pinned compiler,
tests the two new modules, denies Clippy warnings, and runs the three new
bounded arithmetic checkers. It exclusively creates `issue24/evidence/checks.json`
and preserves failures/partial subprocess output; a timeout terminates the
owned process group and does not imply any mathematical negative. Do not
rerun an already successful old experiment. No main or production code changes.

The next theoretical discriminators are already in progress: a periodic
background plus sparse deviations that uses the ideal rank without dense
querying, explicit online residue-partition transitions, and higher-dimensional
frame redundancy. They are subsequent checkpoints, not declared completed by
the first prototype's execution.

## C16 — first new exact checks passed; further constructions continue

C15 source was published at `544862f8652e6e9621567d6999e9c80831fbe036` and
both issues were updated before execution. The declared driver executed once
with that exact HEAD and verified all candidate/checker source hashes.
All seven commands passed: format, exact compiler identity, nine Rust tests,
Clippy with warnings denied, transition bounds, direct-output cyclic ideal
rank and future-observability checks. No timeout, candidate failure or
historical experiment rerun occurred. `issue24/evidence/checks.json` retains
the complete compact result; `issue24/REVIEW-ROOT.md` records root's independent
review of the other authors' proofs/checker and the actual finite scopes.

The independent-bounds reviewer read the result without rerunning it and
confirmed 4,774 joint / 1,224 scalar / 90 membership cases, matching script
and manifest hashes and all eight inspected review-file identities. The
remaining exact counts and important generalization limits are retained in
the result and root review. Passing establishes finite correctness evidence,
not a full engine or hardware result.

Research proceeds beyond the first local prototypes: a periodic dense
background plus current sparse deviations admits a rank-sized aggregate core;
partition overlap gives an explicit optimal online supplementary-read plan;
and higher-dimensional frames sharpen the locality-redundancy gap. These
are under separate proof development and have not been included silently in
the C15 executed source. They will be frozen and checked at their next
checkpoint. #19/#24 remain active; #22/#23 retain their state.

## C17 — second source freeze, with independent mathematical review

The new periodic quotient represents a dense periodic difference background
by a minimum-rank d-coordinate core, with one-coordinate residual reads and
updates. Current sparse defects handle every ordinary point mutation exactly;
the full raw factors and ordinary-product carries remain available and charged.
The partition migration theorem gives an explicit optimum for arbitrary new
linear observations from old weighted partition sums. For fixed factor weights
and periods d,e dividing q, its information deficit is e-gcd(d,e), whereas
the exact supplementary raw-read cost is v*q*(1-gcd(d,e)/e). An explicit
O(d+e+tau) decoder attains the latter bound without a generic sparse search.

The compatible frame now has an all-characteristic rank proof in every fixed
dimension. Its exact one-write field-cell requirement is
(binom(d,2)+1)*N, exceeding logical dimension d*N-d by
binom(d-1,2)*N+d. A two-charge graph-flow example and an explicit canonical-path
repair example separate small defect information from large materialized
support. These are precisely scoped representation barriers, not universal
lower bounds on all implicit designs.

Independent reviews checked the periodic algebra/implementation and migration
theorems, and the higher-frame proof/checker. Review found a GF(2) finite-check
coverage gap in deterministic test potentials before any execution; corrected
potentials include explicit nonzero assertions. The executable source adds
only four periodic Rust tests and two new exact checkers. The first nine tests
and three C15 checkers are not scheduled again. See
`issue24/EXTENSIONS-VALIDATION.md` and `scripts/run_extensions.py` for the
published source identity gate, command budget and exclusive evidence output.

All second-stage results remain unexecuted at this source freeze. Pure theory
on future-visible coefficient changes and equality in one-write storage is
being developed separately; it must not be silently attributed to the Rust
module. No production engine modification or main merge is involved.

## C18 — second exact execution passed; no old check rerun

C17 source was published at `d0cb1cee6681e01f514675144830251485543613` and
recorded in both issues before execution. The declared extension driver ran
once and all six commands passed. Exact Rust 1.100.0, formatting and all-target
warnings-denied Clippy passed. The four new periodic tests passed while all
nine C15 tests were explicitly filtered out. The two new Python checkers
passed: 13,692 weighted migration cases, 140 periodic cases, 76,504 read-set
decisions, 202,070 decoder cases, nine higher-frame matrices, 156 translation
queries and 343 canonical-path/gauge cases. No failure or timeout occurred.

`issue24/evidence/extensions.json` contains full source and compiler provenance;
`issue24/EXTENSIONS-RESULTS.md` states the actual scope and limits. Successful
checks are read on recovery, not rerun. The old screen and graphic producer
remain untouched. The next work is already beyond local-prototype tuning:
future coefficient-span quotients, reachable-encoding entropy, and rigidity
or nonlinear freedom in optimal one-write frames. Those pure-theory drafts
are separately reviewed and are not attributed to the tested module.

## C19 — future coefficient languages and sharp locality tradeoffs

The research continued after both successful local witness executions.
`ACTIVE-COEFFICIENTS.md` gives the exact rd-coordinate future quotient for
a fixed coefficient control span, attaining local genuine bulk mutations
while retaining and charging raw state and current defects in the full API.
`ONE-WRITE-EQUALITY.md` proves at least Q^M reachable physical representations
for M projective update directions, even with extra slots, using an attributed
classical Hamming induced-edge bound and a self-contained entropy proof.
Its equality and short-relation arguments classify rigid endpoints while
preserving explicit nonlinear and non-collinear-clique counterexamples.

`HIGHER-FRAME-RIGIDITY.md` supplies the missing no-four-column-dependence
certificate for every cubical dimension by face/support overlap. It gives
matching raw and affine correlation query bounds at the minimum one-write
endpoint, and carefully distinguishes the full native bilinear observation.
`MULTIPERIOD-TRADEOFF.md` separates R=degree(polynomial lcm), ell=integer lcm,
and S=sum(periods): exact future dimension, minimum one-write state, and
minimum one-probe state respectively. All three endpoints have constructors;
one-probe queries also force one changed cell per distinct period on each
nonzero native increment. For two periods a minimum-rank two-write basis is
explicit, with its omitted-bin reconstruction fully charged.

`TWO-WRITE-RIGIDITY.md` uses a self-contained specialization of classical
Whitney star recognition to sharpen that comparison. Over GF(2), for
coprime periods a,b>=3, every minimum-dimensional linear encoding with
two-cell point changes has an original query requiring all a+b-1 cells,
even for adaptive nonlinear query algorithms. Storing one more cell gives
one-probe queries at the same two-change update bound. The a=2,b=3
counterexample preserves the precise theorem boundary.

All five proof documents received independent mathematical review; root's
review explicitly identifies its own collaborative contributions and their
separate independent checks. Existing polynomial, observable-quotient,
periodic-difference, Hamming-covering/isoperimetric and Whitney antecedents
are credited using inspected primary sources. No fieldwide originality,
formal proof-kernel, engine or hardware performance claim is inferred.
This is pure theory after C18: no additional Rust tests or mathematical
checkers ran. `issue24/STAGE-REPORT.md` consolidates the results and
`issue24/NEXT.md` preserves the unresolved constructive program. The
foundation remains ACTIVE; both completed correctness matrices are read
on recovery, not repeated.

The pre-publication integrity check matched all 134 protected original C13
files byte-for-byte, excluding only this journal and the parent recovery
entry. All 14 C17 prototype/script files and both completed evidence records
also match their published bytes. `issue24/evidence/continuation-integrity.json`
records the exact scope and digest. An initial read-only helper guard was too
narrow for permitted newly added issue24 paths; it was corrected and its
reason retained in the audit record. This was not a candidate experiment or
a change to execution source. No protected original content differed.
