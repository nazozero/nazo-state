# Data-layout research — recovery entry point

- Issue: https://github.com/nazozero/nazo-state/issues/3
- Branch: `research/data-layout-20261129`
- Fixed baseline: `306d40af3cbf2fa591ddc7735064078ce2000903`
- Stage: 1, exact prototypes implemented and 14 focused library tests and all-backend workload oracle passed; preparing the reviewed measurement freeze.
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
- [ ] Push before timing; capture actual host and repeated raw aggregates.
- [ ] Run dictionary and full-engine comparisons as separate semantic tiers.
- [ ] Independent review; retain/reject per candidate using evidence.

## Recovery procedure

Check out this branch, verify baseline above, read this file and `DERIVATION.md`, then read the latest Issue checkpoint comment. Build with `cargo +1.100.0 ...` (or a directly verified 1.100.0 binary). Keep research code in this nested workspace so production is unchanged. Do not open other research branches during this first independent round. Only minimal per-trial aggregates, reproducible inputs/seeds, commands and compact provenance belong in git; no bulk traces, build products or vendored sources.

Next concrete action: implement the three falsifiable prototypes and a shared deterministic operation contract; reject the fourth if a collision witness exists. The overall research remains open even if this stage rejects every candidate.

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
