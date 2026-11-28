# Data-layout research — recovery entry point

- Issue: https://github.com/nazozero/nazo-state/issues/3
- Branch: `research/data-layout-20261129`
- Fixed baseline: `306d40af3cbf2fa591ddc7735064078ce2000903`
- Stage: 1, reviewed frozen prototypes; 1,200 first-matrix trials and 60 longer/larger read-confirmation trials complete. All 108 unchanged-engine reference trials have also completed; numerical analysis and finite-theory checks are next.
- Toolchain: **Rust 1.100.0**, official distribution; see `provenance/`.
- Independence: only baseline main source and public prior art read. No other parallel researcher's candidate branches, Issue bodies or results read.
- Production changes: none. No merge authorized without independent review.

## Frozen first-round questions

1. **Address-residue pages.** Can a bijective mapping of exact `u64` keys use the page address to omit enough identity bits to fit four native `u64` values and their exact residual identities in one 64-byte page? What is the load / overflow penalty?
2. **Paired vacancy borrowing.** Can a page borrow vacant lanes from its fixed partner, retaining exact identity with explicit ownership bits, enough to pay for extra lookup traffic? Compare the same representation with borrowing disabled. This is a hypothesis about a layout tradeoff, not an originality claim.
3. **Rank-addressed dense payloads.** Can occupancy plus local prefix rank replace per-record pointers while retaining native generic values and bounded movement? Account for insert/delete shifts, variable page allocation and repeated reallocation.
4. **Metadata-free relocation (mathematical candidate).** Can the same compressed residue be moved among multiple home pages without recording home choice? Seek an exact counterexample before any implementation.

These are falsifiable candidates derived here, not claims of new algorithms. Quotienting, two-choice hashing, rank/select and bucket packing are established; source audit must determine whether any residual contribution is new. Do not rename known methods as original research results.

## Work queue

- [x] Create Issue, independent branch and fixed baseline.
- [x] Inspect baseline point paths and mutation/transaction contracts.
- [x] Install/verify Rust 1.100.0 without altering shared toolchains.
- [x] Freeze first-round hypotheses before reading other parallel candidate work.
- [x] Complete physical/information model, invariants and counterexamples.
- [x] Implement minimal safe Rust prototypes; word-certificate ablation added before timing.
- [x] Differential tests, collision/deletion/resize and payload ownership checks (14 library tests plus 1 all-backend oracle test).
- [x] Push before timing; capture actual host and repeated raw aggregates.
- [x] Run dictionary matrix and separate read confirmation with complete manifests.
- [x] Run the separate full-engine reference screen (108 trials, zero reported errors; invariant checks passed).
- [ ] Independent review; retain/reject per candidate using evidence.

## Recovery procedure

Check out this branch, verify baseline above, read this file and `DERIVATION.md`, then read the latest Issue checkpoint comment. Build with `cargo +1.100.0 ...` (or a directly verified 1.100.0 binary). Keep research code in this nested workspace so production is unchanged. Do not open other research branches during this first independent round. Only minimal per-trial aggregates, reproducible inputs/seeds, commands and compact provenance belong in git; no bulk traces, build products or vendored sources.

Next concrete action: run the unchanged full-engine reference screen using `scripts/engine_controls.py`, then the bounded finite origin/movement synthesis specified in `SECOND_ROUND.md`. The overall research remains open even if this stage rejects every candidate.

## Checkpoint 2 evidence

`PRIOR_ART.md` classifies H1–H3 as established mechanism families, not original algorithms. H4 has a concrete indistinguishability witness. H1b uses full-word certificates at identical 64-byte page size to isolate bit unpacking costs. Both layouts and both placement policies pass the same differential/collision/growth tests. `RANK_NOTES.md` gives ownership proofs and exact bounds; `REVIEW_COMPONENTS.md` records a separate reviewer and identifies stale overflow after primary deletions. Primary-file mutation is still zero. Next: finish/review the deterministic harness, run it only after a pushed freeze, then obtain independent methodology review.

## Measurement freeze (checkpoint 3)

The nested workspace is pinned to Rust1.100.0 and has a dedicated correctness CI workflow. The independent methodology review identified and corrected overlapping seed datasets, mixed-configuration medians, incomplete resume rows and orphan Valkey groups. `RUNBOOK.md` defines measured contracts and excluded claims. The final runner freezes source and binary identities and fsyncs each trial.

Plan: 1,200 dictionary/context trials (10 backends x 6 scenarios x 4 sizes x 5 seeded layouts), then a separate 108-trial unchanged-engine reference screen. No source or binary edits during either phase; stop on oracle/errors. Any large-footprint follow-up will get its own manifest and summary. Results are compact per-trial aggregates, never per-request dumps.

Related active subproblem: #8, origin-information versus movement. `ORIGIN_MOVEMENT.md` proves a restricted zero-origin-state / zero-relocation capacity bound and supplies a known-technique constructive upper bound when one relocation is permitted. No literature originality claim. `scripts/verify_origin_movement.py` checks finite combinatorial steps (not all algorithms). The independent reviewer will scrutinize the mathematical model as well.

## Checkpoint 4: independent mathematical review

The separate reviewer accepted the restricted singleton-deletion / partition / pigeonhole argument in `ORIGIN_MOVEMENT.md` and independently ran its finite verifier. `INDEPENDENT_REVIEW.md` records exact scope and final source hashes. The full H1 map is explicitly outside the fixed-region theorem because it has overflow. Both baseline CI and the dedicated Rust1.100.0 research workflow passed on measurement freeze `4282ab1429a7881bde9cec80fc1c1e56ab9e3963`.

The dictionary matrix is actively running from that exact frozen source/binary; only documentation and small verification output change in this checkpoint. No measurement conclusion yet. Resume with the command/manifest in `results/dictionary.csv.manifest.json`; no input source or binary may change during this phase.

## Checkpoint 5: complete first measurement phase

All1,200 trials and coverage validation completed successfully. `PRELIMINARY_RESULTS.md` gives exact first-matrix medians and limitations; `results/dictionary.csv` contains all minimal per-trial aggregates. Word-encoded page dependent reads remain a signal worth confirmation, while hit/miss/churn/growth results rule out a broad win in this screen. Churn measurably increases overflow and can reverse the initial space advantage.

Next concrete action: run the predeclared 60-trial larger-footprint/longer-read confirmation on the same frozen binary, then the separate full-engine control matrix. Keep the two configurations separately summarized. `SECOND_ROUND.md` independently rejects a permutation-parity candidate and specifies the exact finite information/movement synthesis problem for #8. A small finite solver is being prepared outside frozen inputs and has not been run.

## Checkpoint 6: read confirmation complete

All 60 additional trials passed the same oracle and coverage validation, with unchanged measurement source and binary. `READ_CONFIRMATION.md` gives the separately summarized evidence: word layouts win dependent hits for every matched seed in this screen, and lose independent hits for every matched seed. The 8,388,608-key word-paired median is 202.505 ns versus 295.883 ns for hashbrown on dependent hits, and 47.518 ns versus 35.262 ns on independent hits. No PMU or general engine claim follows.

`PHYSICAL_MODEL.md` now accounts for information, reserved capacity, overflow, initialization, movement and transient growth. Save this checkpoint before the 108-trial unchanged-engine reference phase. Its command is in `RUNBOOK.md`; all measurement scripts and source remain frozen. The first and confirmation CSVs are retained as minimal aggregates with LF line endings; no payload or measured value was changed by line-ending normalization.

## Checkpoint 7: full-engine raw evidence saved

All 108 unchanged Nazo/Kevy Embedded/Valkey reference trials completed with zero errors, attempted=successful and every workload invariant passing. Raw minimal aggregates are `results/engine-controls.csv` (SHA-256 `50f62ee2d8f23fbdebdeeac05b496dd2b8b34f9d049dffc0004c80327cc1a16a`) and `results/engine-controls.manifest.json`. The source/binary guards passed; production and benchmark sources still match the fixed baseline. Numerical summarization and independent evidence review are in progress. No candidate is integrated into these engines.

All hardware timing has ended. The next expensive operation is the bounded finite origin/movement synthesis, to begin only after its source and recovery commands are pushed. New theoretical files live under `theory/`, outside the frozen measurement inputs.

## Checkpoint 8: finite-theory source freeze

`theory/` contains a reviewed finite closed-state MILP model, a separate exact witness-verification path, and a K4 endpoint construction with a human-readable case proof. The last-hole obstruction rules out full four-slot capacity at three residues with zero relocation. The proposed K4 construction permits one relocation for that finite six-key universe; it is not an arbitrary-residue algorithm or a literature novelty claim. A local-decoder obstruction identifies why extending it by reusing endpoint partitions cannot work.

Syntax checks passed, but no solver or K4 enumeration has run before this checkpoint. The bounded command list, actual Python/SciPy runtime and failure/recovery policy are in `theory/README.md`. Run the five anchors sequentially, retain their compact evidence, verify the K4 witness, and only then make the one predeclared 30-second four-residue probe. CI now checks the standard-library mathematical verifier and K4 witness without requiring a numerical solver.

## Checkpoint 9: finite separation and engine analysis

The K4 construction passed exact enumeration: 151 layouts, all 57 allowed logical key sets and 846 legal updates, at most one old-record movement. The last-hole proof rules out zero movements for the same four-slot/three-residue model. The numerical m4q3d1 search reached its 30-second limit without a witness; this unsuccessful outcome is retained. The known construction also satisfies the original MILP activation constraints, so the timeout does not refute it. `theory/RESULTS.md` retains proofs, compact witnesses, negative anchors, source identity and reproducing commands.

`ENGINE_CONTROLS.md` and `analysis/engine_summary.py` provide checked 36-cell full-engine summaries, including raw ranges and sampling/transport/transaction-adapter limits. All 108 rows and arithmetic/invariants have been independently reviewed. Next: the single predeclared m4q4d1 probe after this checkpoint is pushed, then final stage synthesis and independent disposition.
