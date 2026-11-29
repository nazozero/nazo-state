# Round two: computational complexity and algorithms

## Identity and recovery

- Issue: https://github.com/nazozero/nazo-state/issues/19
- Branch: `research/round2-complexity-20261129`
- Frozen baseline: `306d40af3cbf2fa591ddc7735064078ce2000903`
- Research date: 2026-11-29, Asia/Shanghai.
- Required compiler: **Rust 1.100.0**, Edition 2024, stable. Do not substitute a newer patch release in measured comparisons.
- Status: ACTIVE. No new general algorithm, originality, or complete-engine speedup established.

Read this file, `JOURNAL.md`, `CONTRACT.md`, and all completed source/model/prototype documents before resuming. Read only explicitly pinned first-round evidence and this branch. Do not read other contemporaneous round-two candidate branches, issue bodies, PRs or results. Internal source verification and later independent review belong to this investigation.

## Current state

The baseline and frozen first-round findings/failures were read; see `FIRST_ROUND.md` for precise coverage. All three source-verification packages are saved in `sources/`. `MODEL.md` has two completed internal independent proof reviews, complete finite coefficient/partition evidence, and a preserved H=5/two-update solver-reported UNSAT without an independently checked proof certificate. Seven safe Rust tests passed. Independent Rust/measurement-method review accepted the corrected exploratory driver; see `REVIEW-CODE.md`. The 228-row matrix has not yet run at this source-freeze checkpoint. No other second-round candidates were inspected. See `PUBLISH.md` for publication.

Rust 1.100.0 actually runs and the baseline passed 43 runtime tests plus 2 doctests. Lean/perf/Valkey remain absent from PATH. CPU affinity does not establish exclusive physical hardware, topology/reservation evidence is unavailable, and hardware-cycle perf_event_open failed with errno 2. Formal hardware experiments are blocked. `evidence/environment.json` and `baseline-tests.json` preserve this admission state. Exact proofs, finite checks and explicitly exploratory timing can continue.

## Next exact actions

1. Confirm this complete driver/runbook source freeze is published and the local HEAD matches it. Run `python research/round2-complexity/scripts/build_screen.py` from the repository root; it checks exact Rust 1.100.0 and records the actual build. Do not commit the build manifest before the screen: its source HEAD must still match.
2. Run exactly the declared matrix: `python research/round2-complexity/scripts/run_screen.py --rounds 3 --operations 131072 --cpu 4`. No concurrent computation may run within this investigation. It records all 228 rows and raw latency samples, charges drain cost, rejects overwrite, and preserves failures. Do not describe taskset as exclusive hardware. On interruption preserve the partial files, inspect the manifest, and use a new output name for any justified rerun.
3. Validate every returned state/digest, independently reconstruct traces/sampling/model counts and summaries, and record accept/reject decisions. None of these fixed-slot scalar candidates currently meets full-engine semantics. Publish complete raw evidence before any further search or expensive operation.
4. For the H=5 sparse question, obtain a checkable negative certificate or a mathematical proof before strengthening the solver result; no blind repeated solves are queued.
5. Formal hardware comparison remains blocked by absent exclusive physical resources and usable PMU access; all missing metrics remain missing.

### Allowed pinned first-round evidence

   - concurrency: `176f2823da04b5c55d5f4d38bcc2077657a9303b`, `research/concurrency/`;
   - data layout: `5fc11dd75f7d51daad150d85bee7c238cb87e671`, `research/data-layout/`;
   - independent state model: `077272bbb76d34bf13019087d81b9240439d0a9b`, `research/independent-state-model/`;
   - space-time: `9353124e2b9ad346e434d823a42eb5c6b073d64f`, `research/spacetime/`.

Before expensive operations, write the expected output, source freeze, command, stop conditions and restart instructions here or in the journal, then commit and push. After each effective step, commit/push and replace the issue body with the current state and next discriminator. A checkpoint, timeout or local result is not research completion. No merge without independent review.
