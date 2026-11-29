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

## Completed effective steps

Read the central proof and source of the fixed-scalar SC kernel and the AR IRIW witness; the count-only expiry-horizon argument; the space-time factorization and product-order model; the staged-minimum/dirty-inventory proofs; and the dynamic-directory proof, critique and primary-source mapping. These yield no new blocker in those explicitly restricted results.

Three cross-track propositions have parameterized proofs and independent finite checks:

1. Exact asynchronous dependency frontiers are order ideals under stated reachability assumptions. Width gives an information bound and a *fixed prefix-stream partition* bound, not a general vector-clock/order-dimension bound.
2. A physical scan can retain its finite work bound despite migration without a prebuilt incarnation list when a crossing migration discharges the continuously due target under source/destination protection and the scanner advances its cursor before unlocking. The notification-transfer alternative is only a future hypothesis. The exact slot-lock/cursor order and an incorrect cursor-after-unlock variant have been checked.
3. The encoding audit's tree-incidence swap has transient internal ghost labels, while an ordered prefix has a constant-support boundary residual. Binding that residual to the physical representation is a distinct open concurrent-protocol problem.

These are mathematical transfer results / new audit deductions, not established original algorithms. Published collector barriers are mandatory prior art. No timing experiment is started or required.

`CROSS_PROOF_REVIEW.md` independently reviews the new two-probe rigidity, tree
locator, fixed-code cut decoder and marked Graver corollary. The original
two-ended tree walk has a tight four-vertex residual, with a constant-state
proof and 2,502,739 checked partial states; a two-vertex residual requires a
single-ended traversal. Both are viable mathematical candidates, with different
temporary-storage costs. A dense-BFS complexity misstatement was reported and
corrected by root; the cut theorem and adaptive optimality remain valid.
`check_cross_proofs.py` and `cross-proof-checks.json` preserve independent
structural, adaptive-decision-tree and marked-update checks plus source hashes.

## Next concrete actions

- Root or another independent reviewer should challenge `MIGRATION_BARRIER.md`, `PATH_BOUNDARY_CERTIFICATES.md` and their finite checkers. Reproduce to temporary outputs; no timing reruns are needed.
- Use `CLAIM_LEDGER.md` for the accepted/refuted/unresolved classifications and `MEASUREMENT_AUDIT.md` for complete numeric scope.
- The next research task is a mathematically specified pending-correction protocol with a charged descriptor locator and lifetime scheme; do not promote the constant-support algebraic residual into an implemented concurrency claim.
- Compare the two-frontier/four-residual and single-frontier/two-residual forms
  on complete descriptor, temporary-path and publication costs before selecting
  one; the first counterexample did not eliminate the old traversal.
- Keep #19 fixed at the root snapshot, and preserve its incomplete status.

The parent performs every commit and push. No agent-owned Git mutation is performed here.
