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

The baseline and frozen first-round findings/failures were read; see `FIRST_ROUND.md` for precise coverage. Three internal source-verification tasks cover complexity/SAT/algebra, mathematical proof status, and dynamic-data-structure bounds. They do not inspect concurrent candidates. The initial checkpoint was published as `60354bba7d865a87e31991e581ca2ae306f295d5` using the GitHub connector; see `PUBLISH.md` for the shell credential limitation and recovery procedure.

Rust 1.100.0 actually runs and the baseline passed 43 runtime tests plus 2 doctests. Lean/perf/Valkey remain absent from PATH. CPU affinity does not establish exclusive physical hardware, topology/reservation evidence is unavailable, and hardware-cycle perf_event_open failed with errno 2. Formal hardware experiments are blocked. `evidence/environment.json` and `baseline-tests.json` preserve this admission state. Exact proofs, finite checks and explicitly exploratory timing can continue.

## Next exact actions

1. Finish the source audits and independently inspect the reusable construction/theorem statements. Publish each completed source memo before expensive follow-up.
2. Derive eager RIR, task-specific compressed hints and lazy-hint candidates with joint update/query/space costs. Prove the exact identity and a restricted one-update locality bound before coding.
3. Build a safe dependency-free Rust prototype, exhaustive finite coefficient checks and a declared one-update-hint search/certificate; verify against a direct-value oracle.
4. Count exact operations, test missing data/snapshot/lifetime assumptions, and only then run any explicitly exploratory timing. Formal benchmark admission remains blocked.

### Allowed pinned first-round evidence

   - concurrency: `176f2823da04b5c55d5f4d38bcc2077657a9303b`, `research/concurrency/`;
   - data layout: `5fc11dd75f7d51daad150d85bee7c238cb87e671`, `research/data-layout/`;
   - independent state model: `077272bbb76d34bf13019087d81b9240439d0a9b`, `research/independent-state-model/`;
   - space-time: `9353124e2b9ad346e434d823a42eb5c6b073d64f`, `research/spacetime/`.

Before expensive operations, write the expected output, source freeze, command, stop conditions and restart instructions here or in the journal, then commit and push. After each effective step, commit/push and replace the issue body with the current state and next discriminator. A checkpoint, timeout or local result is not research completion. No merge without independent review.
