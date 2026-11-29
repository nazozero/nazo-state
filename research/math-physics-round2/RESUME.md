# Mathematical physics / discrete state research — round 2

## Identity and restrictions

- Issue: <https://github.com/nazozero/nazo-state/issues/17>
- Branch: `research/math-physics-round2-20261129`
- Baseline: `306d40af3cbf2fa591ddc7735064078ce2000903`
- Research cutoff: 2026-11-29, Asia/Shanghai.
- Do not read concurrent second-round research candidates. Only the frozen
  first-round references below are permitted as project research inputs.
- Do not merge main. No novelty or performance superiority has been established.
- Toolchain: exactly Rust 1.100.0, Edition 2024. Existing shared `stable` is
  1.100.1 and must not be silently substituted.

## Frozen first-round inputs

| Track | Issue | Commit |
| --- | --- | --- |
| Concurrency | #2 | `176f2823da04b5c55d5f4d38bcc2077657a9303b` |
| Data layout | #3 | `5fc11dd75f7d51daad150d85bee7c238cb87e671` |
| Independent models | #4 | `077272bbb76d34bf13019087d81b9240439d0a9b` |
| Spacetime | #5 | `9353124e2b9ad346e434d823a42eb5c6b073d64f` |

All four commits have been fetched explicitly, without fetching other research
branches. Read their reports with `git show <commit>:<path>`; do not inspect newer
branch heads. Baseline code is in the repository root.

## Current state

1. Main and first-round reference SHAs verified; independent Issue created.
2. Public mathematical sources are being audited in parallel (fluids and gauge
   theory). Exact theorem statements, Lean endpoints, paper-to-code alignment,
   independent assessment and local rebuild status are separate evidence fields.
3. An isolated toolchain installation is in progress outside the repository:
   `/workspace/scratch/d692b3b2d8c8/toolchain`. Do not alter shared toolchains.
4. Host exposes 9 virtual CPUs and a Xeon Platinum 8573C model string. Sysfs CPU
   topology and cgroup controls are absent. Exclusive physical resource ownership
   is **not established**. CPU pinning would not establish it.

## Next executable actions

1. Verify `rustc -vV` for the new exact 1.100.0 installation and save the manifest.
2. Audit baseline semantics and all four first-round reports; record failure
   constraints without treating old hardware measurements as current evidence.
3. Record mathematical sources, versioned formalization and independent critiques.
4. Derive multiple discrete candidate models and counterexamples; choose a minimal
   safe Rust prototype only after stating invariants and comparison semantics.
5. Commit and push each effective step, updating Issue #17 with commit SHA and
   next action. Save another checkpoint before long builds or experiments.

## Research gates

- Correctness: explicit state machine, linearization/isolation assumptions,
  reclamation safety, exact expiry, wraparound and crash semantics where relevant.
- Originality: distinguish established techniques, engineering combinations,
  new restricted lemmas, and unproven research hypotheses.
- Experiments: preserve raw observations and seeds in small complete datasets;
  never call shared-host diagnostics an isolated performance result.
- End condition: no local prototype, session boundary or exhausted context closes
  the research. Leave unresolved gates and a concrete continuation path visible.
