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

Initialization only. Baseline cloned and its semantics read. First-round Issue
summaries read; pinned full reports are next. No new algorithm, correctness,
originality, or performance claim is made.

The starting environment has git, Python, and network access to the official
Rust distribution endpoint, but no Rust/Cargo/Lean installation. The official
1.100.0 manifest returned HTTP 200. CPU affinity exposes nine vCPUs on an Intel
Xeon Platinum 8573C virtual host; `/sys` and cgroups are not exposed. This is
not yet evidence of exclusive physical cores. No benchmark has run.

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

1. Install the official Rust 1.100.0 minimal toolchain and record full versions.
2. Fetch only the four first-round commit IDs above; read their reports/failures.
3. Audit RH/Dirichlet GRH, BSD and Hodge source/Lean endpoints and independent
   checks as of the date boundary; assess actual computational constructions.
4. Derive candidates and cost budgets before selecting implementations.
5. Establish what hardware isolation can be verified; do not mislabel affinity
   alone as exclusive hardware or diagnostic timings as formal evidence.

