# Lifecycle / concurrency scientific audit

Parent issue: #21. All evidence is frozen; no original research branch or Issue is modified.

## Inputs

| Issue | Commit | Research directory |
|---|---|---|
| #2 | `176f2823da04b5c55d5f4d38bcc2077657a9303b` | `research/concurrency` |
| #4 | `077272bbb76d34bf13019087d81b9240439d0a9b` | `research/independent-state-model` |
| #5 | `9353124e2b9ad346e434d823a42eb5c6b073d64f` | `research/spacetime` |
| #17 | `1a39d0574fcad0a918adee4995b790296e4b6292` | `research/math-physics-round2` |

Read-only archives are under the root audit's `frozen/{issue}` directory. Linked issues #6, #7, #11, #12, #13, #14 are in `../evidence/github-snapshot.json`.

## Current effective step

Read the central proof and source of the fixed-scalar SC kernel and the AR IRIW witness; the count-only expiry-horizon argument; the space-time factorization and product-order model; the staged-minimum/dirty-inventory proofs; and the dynamic-directory proof, critique and primary-source mapping. These yield no new blocker in those explicitly restricted results.

Two cross-track propositions are being proved and independently finite-checked:

1. Exact asynchronous dependency frontiers are order ideals under stated reachability assumptions. Width gives an information bound and a *fixed prefix-stream partition* bound, not a general vector-clock/order-dimension bound.
2. A physical scan can retain its finite work bound despite migration without a prebuilt incarnation list if every move crossing out of the unscanned domain either discharges the due obligation or publishes a sound witness before it escapes. A concrete slot-lock/cursor ordering will be tested, including an incorrect cursor-after-unlock variant.

These are mathematical transfer results / new audit deductions, not established original algorithms. Published collector barriers are mandatory prior art. No timing experiment is started or required.

## Next concrete actions

- Finish complete proofs and independent finite checks, preserve counterexamples.
- Independently reaggregate the four tracks' retained timing files and check claimed winners/cost denominators.
- Finish the result ledger with accepted, refuted, unresolved, and stage-appropriate follow-up tasks.
- Review the encoding agent's new sequential construction for concurrent publication/borrow obligations; do not conflate a correct endpoint transform with a correct concurrent operation.

The parent performs every commit and push. No agent-owned Git mutation is performed here.
