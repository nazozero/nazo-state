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

The baseline was cloned and its semantic contract inspected. The first-round issue snapshots #2–#5 identify four frozen evidence commits; their full reports still need reading. Three internal source-verification tasks cover complexity/SAT/algebra, mathematical proof status, and dynamic-data-structure bounds. They do not inspect concurrent candidates.

The host initially has no Rust, Lean, perf, Valkey, or Kevy executable. Official Rust 1.100.0 release metadata is accessible. Its distribution manifest and rustup installer have downloaded to scratch, but installation has not run. CPU affinity alone does not establish exclusive physical hardware. Formal hardware experiments are blocked until isolation and PMU capabilities are established.

## Next exact actions

1. Push this initialization checkpoint and update Issue #19.
2. Install the official Rust 1.100.0 toolchain, record its complete version and provenance, and compile the immutable baseline with it. Do not label source metadata as a tested compiler.
3. Fetch only these first-round commits and read the cited reports, failures and proofs:
   - concurrency: `176f2823da04b5c55d5f4d38bcc2077657a9303b`, `research/concurrency/`;
   - data layout: `5fc11dd75f7d51daad150d85bee7c238cb87e671`, `research/data-layout/`;
   - independent state model: `077272bbb76d34bf13019087d81b9240439d0a9b`, `research/independent-state-model/`;
   - space-time: `9353124e2b9ad346e434d823a42eb5c6b073d64f`, `research/spacetime/`.
4. Independently read original papers/formal theorem statements from the source memos; classify every proof status and computational model.
5. Derive several falsifiable candidates, charge every preprocessing/update/read/output cost, construct counterexamples, then implement the surviving or diagnostic minimal prototypes.

Before expensive operations, write the expected output, source freeze, command, stop conditions and restart instructions here or in the journal, then commit and push. After each effective step, commit/push and replace the issue body with the current state and next discriminator. A checkpoint, timeout or local result is not research completion. No merge without independent review.
