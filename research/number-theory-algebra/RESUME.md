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
`sources/` and `BASELINE_AND_SCOPE.md`. `CANDIDATES.md` contains C1–C8 with
counterexamples and cost bounds. Exact finite checks passed; raw JSON is in
`results/finite-models.json`. Rust1.100.0 is installed and verified; use
`/home/agent/.cargo/bin/cargo +1.100.0` in this workspace.

C1, C2 and five controls are implemented and independently reviewed in `kernel/`.
All new source forbids unsafe. Default 2+17+6 tests and diagnostics2+17+7 tests
passed; the independent review and logs are under `review/`. Baseline runtime43
and doc2 tests passed with Rust1.100.0. The full diagnostic matrix has completed
at source `974df0170de3a79ea8e5baac74979a7ceb2394f1`; every raw row and build/runtime
provenance is under `results/diagnostic-01/`.

The pre-timing source freeze includes a controlled build/provenance checker,
serialized diagnostic runner and complete matrix/lifecycle arithmetic validation.
`EXPERIMENT_PLAN.md` records every pre-run review refinement. Hardware exclusivity
remains unverified; the runner deliberately records diagnostic status.

Independent numeric review has passed all raw/source/binary hashes, matrix
identities, denominators, 4,480 independently regenerated digests and all derived
tables. **Reject the measured C1/C2 kernels for integration:** each has0/128
strict phase-median wins and0/16 lifecycle-median wins against the strongest
matching controls. `RESULTS.md` records all cells, absolute examples, spread,
limitations and the distinction between this implementation and its wider
algorithmic family. The portable checker and its actual output are under
`review/results-review.*`; author self-audit is separately labeled.

The C7 two-probe square-model boundary and three-probe/redundant-star
counterexamples are proved and finite-checked in `SPARSE_BOUNDARY.md`. C8 is
complete in `SPARSE_REPAIR.md`: `A u=0, a u=b-a z` gives exact component repair
costs, linear-cost insertions with redundancy, and a tight insert-only total.
Independent graph/brute-force comparison passed1,646,644 residual cases. The
larger balanced sequences check construction, not every possible repair.
Neither boundary solves arbitrary-key row selection or establishes originality.

`SLOT_LABEL_SPAN.md` settles the all-permutations fixed-decoder subcase: affine
dimension n-1, with the stated zero-sum linear exception. A cycle can save one
symbol but does not give allocated-space savings for eight packed three-bit
labels, and a legal transposition can require a long coordinate interval to
change. This is a hand proof, not an additional executable/hardware claim.

`ENGINE_COMPARISON_GATE.md` specifies native, common-byte and qualified durable
tiers. Unmodified Valkey cannot represent arbitrary native borrowed V/FnOnce;
do not silently weaken the baseline contract or claim all-three full equivalence.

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

Do not overwrite or selectively rerun `diagnostic-01`. From the repository root,
verify the saved evidence with:

```sh
python3 research/number-theory-algebra/summarize_screen.py research/number-theory-algebra/results/diagnostic-01
python3 research/number-theory-algebra/review/results-review.py --output /tmp/nazo-results-review.json
```

The completed matrix has 560 cases and retains all 4,480 aggregate rows. The
arithmetic and independent numeric audits found no errors or missing cells.
Preserve all slow/fast cells and outliers. The independent checker explicitly
reports an unavailable historical binary as `not_replayed` and checks the raw
numbers regardless; it must not silently claim a binary replay in a new clone.

For a future complete reproduction, first inspect the exact frozen commit in a
separate clean checkout, run `build_screen.py`, and call `run_screen.py --cpu 4
--output <new-output-directory>`. Record the new environment and do not call it
a formal experiment without actual exclusive-resource evidence.

Next: resolve the restricted slot-label/online-row-selection question before
another kernel. Specify the reachable label assignments, exact absent-key
verification, key-to-row instructions, bit packing, metadata and native value
ownership. Seek a concrete construction with a proved advantage over direct
packed labels and established retrieval methods; decline mere algebraic
reformulation. The all-permutations linear subcase is already bounded in
`SLOT_LABEL_SPAN.md`; a continuation must identify the actual restricted reachable
states, nonlinear map or new row-choice invariant that changes that conclusion.
Preserve the C7/C8 witnesses in every changed model. Do not
integrate a losing kernel or call a model boundary an original fast index. Formal
exclusive-hardware measurements and a complete-engine
comparison remain distinct gates. Keep Issue#18 open with precise next actions;
no main merge.
