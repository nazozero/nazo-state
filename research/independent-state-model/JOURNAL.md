# Research journal

## Checkpoint 0 — isolated foundation (2026-11-29, Asia/Shanghai)

- Created issue #4 and branch `research/independent-state-model-20261129` from
  baseline `306d40af3cbf2fa591ddc7735064078ce2000903`.
- Read baseline API and semantic/design contract; no parallel research candidate
  was read. A preliminary workspace filename inventory exposed other checkout
  names; their research contents were not opened. All subsequent repository
  access is restricted to this isolated checkout and fixed baseline.
- Available compiler is rustc 1.100.0 (`0ef1bc386`, 2026-11-09), LLVM 23.1.5.
- Visible host: x86_64 Linux 6.18.57, Intel Xeon Platinum 8573C, 9 allowed logical
  CPUs (0..8), approximately 9.7 GiB visible RAM. This is a virtualized/container
  environment; physical topology and cgroup quota files are not exposed.
- Started separate supporting audits of baseline semantics and published lower
  bounds/prior art. Neither may inspect other parallel tracks.
- No experiments run and no candidate chosen at this checkpoint.

Next: run fixed-toolchain baseline tests, finish cost/prior-art inventory, derive
and try to falsify candidate hypotheses before implementation.

## Checkpoint 1 — necessary information and rejected originality claims

- Baseline tests on Rust 1.100.0: 43 regular tests plus 2 doctests passed; 3
  subprocess entrypoints intentionally ignored directly and run by parent tests.
- Derived scoped counterexamples for stale time, owned removal with outstanding
  borrows, and exactly-once speculative callbacks. Added deadline information
  count and a record-only-extension worst-case cleanup argument (`LIMITS.md`).
- Primary-source review found direct precedents for validated location hints,
  one-node deferred timer maintenance (HAProxy v1.8.0, Go, libev), and shared-path
  tournament batch repair (LaB-PQ). Rejected the corresponding originality
  claims. Recorded exact distinctions rather than treating a missing identical
  implementation as evidence of novelty.
- Selected a small deliberately non-novel control experiment to test the physical
  boundary between deferred update work, sparse traversal and dense scans.
  Its formal model, proofs, counterexample, hypotheses and limits are saved in
  `DEADLINE_MODEL.md`. No engine rewrite is justified at this point.
- The std-only index implementations are written. Reference tests and the
  benchmark harness are being prepared independently. They have not yet passed
  validation or produced timing evidence at this checkpoint.
- Checkpoint 0 remote SHA is `404d0b14fb70c70f01e611be9639cae68539c83c`.
  Local HTTPS push lacked credentials; authorized GitHub Git-data APIs are used
  for atomic checkpoints, with remote ref verification and local reconciliation.

Next: complete and validate the seven controls, checkpoint, then run timed and
counter-instrumented passes separately. Retain failures and strong-control wins.

## Checkpoint 2 — coverage candidate and runnable comparison

- The initial seven controls passed six reference-model tests under Rust 1.100.0.
- A new hypothesis pays a per-group coverage bitmap and historical minimum on
  updates to raise a group deadline bound after all live members have reported.
  `COVERAGE_MODEL.md` records its invariant, proof, counterexamples, actual worst
  case and pre-measurement hypotheses.
- Added CoverageTree and the required BlockTree ablation; the latter separates
  grouping/topology gains from the effect of coverage metadata.
- Published-prior-art review found Tree RCU masks and Mattern's historical
  superset-minimum argument. The exact timer specialization was not located, but
  a broad originality claim remains unsupported. This is not described as a
  breakthrough or a new general computational model.
- Independent tests expanded to ten, including bitmap identity, duplicate
  assignments, deleted historical minima and 64-slot group boundaries.
- Harness uses exact pre-timing set validation, counter-free timed replays,
  separate logical work counts, rotated ordering, and mandatory separately
  reported final drainage. It preserves only compact aggregate evidence.
- Final Rust 1.100.0 verification: fmt check, all 10 semantic tests, all-target
  Clippy with warnings denied, and git whitespace check passed. The only lint
  correction was the test generator's equivalent `is_multiple_of(4)` spelling.
- Independent implementation/measurement review found no critical sequential
  correctness defect. Before timing, added sparse occupancy, a cold group member
  and genuine transient early assignments; balanced all 9 order positions with
  9 repetitions. There are now 11 scenarios. Review is preserved in
  `PREMEASUREMENT_REVIEW.md`.
- Timing has not yet begun. Planned sizes are 1,024, 65,536 and 1,048,576 slots;
  nine repetitions, one full warmup, 64 active-sweep cap, fixed seed. The runner
  saves all small per-run aggregates and deterministic work, no large traces.

Next immediately after pushing this checkpoint: build release binary, run the
serial single-CPU matrix, analyze all favorable/adverse cases, independently
review conclusions, and push results before any next expensive experiment.
