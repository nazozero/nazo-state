# Number theory and algebra, independent round 2

Issue: <https://github.com/nazozero/nazo-state/issues/18>
Branch: `research/number-theory-algebra-round2-20261129`
Baseline: `306d40af3cbf2fa591ddc7735064078ce2000903`
Date boundary: 2026-11-29, Asia/Shanghai.

## Resume first

1. Read this file, `JOURNAL.md`, and Issue #18. The most recent pushed commit
   on this branch is authoritative; the issue records its SHA.
2. Keep the baseline fixed. Read only the pinned first-round records below,
   this research track, and published prior art. Do not inspect other
   contemporaneous round-2 issues, branches, candidates, or experiments.
3. Verify `rustc +1.100.0 -Vv` and `cargo +1.100.0 -V`. All new crates must
   use Edition 2024 and Rust 1.100.0. No older-toolchain fallback.
4. Preserve exact contracts, sources, assumptions, proofs, counterexamples,
   unsuccessful experiments, raw compact trial records and reproduction commands.
5. Commit and push every effective research step and update Issue #18. Before
   expensive operations, publish a source freeze and the exact next command.
6. Do not merge main without independent review. This open research program is
   not complete merely because a candidate failed or a session ended.

## Current state

Mathematical sources and first-round evidence have been read and saved in
`sources/` and `BASELINE_AND_SCOPE.md`. `CANDIDATES.md` contains C1–C6 with
counterexamples and cost bounds. Exact finite checks passed; raw JSON is in
`results/finite-models.json`. Rust1.100.0 is installed and verified; use
`/home/agent/.cargo/bin/cargo +1.100.0` in this workspace.

C1, C2 and five controls are implemented and independently reviewed in `kernel/`.
All new source forbids unsafe. Default 2+17+6 tests and diagnostics2+17+7 tests
passed; the independent review and logs are under `review/`. Baseline runtime43
and doc2 tests passed with Rust1.100.0. No timing has run at this checkpoint.

The pre-timing source freeze includes a controlled build/provenance checker,
serialized diagnostic runner and complete matrix/lifecycle arithmetic validation.
`EXPERIMENT_PLAN.md` records every pre-run review refinement. Hardware exclusivity
remains unverified; the runner deliberately records diagnostic status.

## Pinned first-round inputs

| Issue | Commit | First files |
|---|---|---|
| #2 | `176f2823da04b5c55d5f4d38bcc2077657a9303b` | `research/concurrency/RESULTS.md`, `theory.md`, `kernel-review.md` |
| #3 | `5fc11dd75f7d51daad150d85bee7c238cb87e671` | `research/data-layout/README.md`, `INDEPENDENT_REVIEW.md` |
| #4 | `077272bbb76d34bf13019087d81b9240439d0a9b` | `research/independent-state-model/ROUND1.md`, `ROUND2.md`, `HORIZON_LIMIT.md` |
| #5 | `9353124e2b9ad346e434d823a42eb5c6b073d64f` | `research/spacetime/REPORT.md`, `model.md`, `factorization.md` |

Issue list metadata was inspected to identify the first round. No other round-2
issue body or branch was read. Supporting literature agents belong to this one
track, not to the other independent research sessions.

## Next exact actions

From the repository root, after this checkpoint is published and tracked files
are clean:

```sh
python3 research/number-theory-algebra/build_screen.py
python3 research/number-theory-algebra/run_screen.py --cpu 4 --output research/number-theory-algebra/results/diagnostic-01
python3 research/number-theory-algebra/summarize_screen.py research/number-theory-algebra/results/diagnostic-01
```

The matrix has 560 cases and retains all4,480 aggregate rows. Do not launch other
compile/benchmark work during it. Each case validates positive and negative
answers and syncs its raw rows. If interrupted, retain the incomplete output and
record the failure; do not silently mix partial matrices or rerun only losses.

After collection: publish raw evidence, independently review arithmetic and
claims, decide C1/C2 against the strongest matched controls. Do not integrate a
losing kernel. Formal exclusive-hardware measurements and a complete-engine
comparison remain distinct gates. Keep Issue#18 open with precise next actions;
no main merge.
