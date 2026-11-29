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

The baseline and frozen first-round findings/failures were read; see `FIRST_ROUND.md` for precise coverage. All three source-verification packages are saved in `sources/`. `MODEL.md` derives concrete candidate costs and a restricted hint-locality lemma. Initial safe Rust candidates are in `prototype/`; validation is next. Internal independent verification is examining the finite lemma and partitions, and a separate sparse-code search is being prepared. None inspects concurrent external candidates. See `PUBLISH.md` for the connector-based publication procedure.

Rust 1.100.0 actually runs and the baseline passed 43 runtime tests plus 2 doctests. Lean/perf/Valkey remain absent from PATH. CPU affinity does not establish exclusive physical hardware, topology/reservation evidence is unavailable, and hardware-cycle perf_event_open failed with errno 2. Formal hardware experiments are blocked. `evidence/environment.json` and `baseline-tests.json` preserve this admission state. Exact proofs, finite checks and explicitly exploratory timing can continue.

## Next exact actions

1. Format/test the saved Rust prototype with exact 1.100.0; retain the complete validation outcome and any correction.
2. Finish independent `scripts/verify_model.py`, finite partition witness and restricted proof review. In particular, verify k=3,d=1 minimum H=6 rather than the weak counting bound 5.
3. Save the separate H=5, column-weight<=2 finite-search model and script before running it with a bounded timeout. A timeout is unresolved, not UNSAT.
4. Build and publish a measurement driver charging setup, address support, pending logs and final drain; validate checksums before exploratory timing. Formal benchmark admission remains blocked.

### Allowed pinned first-round evidence

   - concurrency: `176f2823da04b5c55d5f4d38bcc2077657a9303b`, `research/concurrency/`;
   - data layout: `5fc11dd75f7d51daad150d85bee7c238cb87e671`, `research/data-layout/`;
   - independent state model: `077272bbb76d34bf13019087d81b9240439d0a9b`, `research/independent-state-model/`;
   - space-time: `9353124e2b9ad346e434d823a42eb5c6b073d64f`, `research/spacetime/`.

Before expensive operations, write the expected output, source freeze, command, stop conditions and restart instructions here or in the journal, then commit and push. After each effective step, commit/push and replace the issue body with the current state and next discriminator. A checkpoint, timeout or local result is not research completion. No merge without independent review.
