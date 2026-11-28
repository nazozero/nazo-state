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

## Checkpoint 3 — complete first matrix; apparent exception needs an ablation

- Completed all 2,673 timed rows (9 variants, 11 scenarios, 3 sizes, 9 balanced
  repetitions) from source `a3263478b8bbd093a6e593ce64d702f080c7c446`.
- All exact-output prechecks and timed digest/drain checks passed. Raw compact
  aggregate evidence and commands/hashes are in `results/round1/`.
- Coverage eliminated the expected dense-renewal reads, but lost to the fastest
  measured control in 32/33 cells. Detailed findings and limits are in `ROUND1.md`.
- One apparent win (1,048,576 slots with one active timer per group) may come
  from inactive-node heap overhead or simply knowing the group has one live
  timer. Add finite-only heap and occupancy-only tree controls before accepting
  that win. No baseline engine change is justified.
- Some short traces show large dispersion; do not present their nanosecond
  diagnostics as production latency. Independent numeric review is underway.

Next: save source/validation for the two stronger controls, then a targeted
confirmation on a second allowed CPU. Research remains open.

## Checkpoint 4 — stronger controls validated before confirmation

- Added finite-only ActiveHeap and OccupancyTree, with explicit invariants and
  predeclared confirmation in `CONFIRMATION_PLAN.md`.
- Independent cross-review found no correctness defects. Two targeted tests add
  cancellation repair/identity reuse and empty-to-full capacity/drain coverage.
- All 12 reference-model tests pass for all 11 variants with Rust 1.100.0; fmt,
  Clippy with warnings denied, Python compile and whitespace checks pass.
- Default repetitions are eleven, preserving all order positions. The runner can
  select a fixed scenario subset. Initial and retained peak metadata are both
  reported, including finite-heap growth; transient allocation overlap is not.
- Round1 numeric audit and control review are in `CONFIRMATION_REVIEW.md`.
- Created linked issue #13 for the independent fixed-metadata horizon-advance
  question. `NEXT_QUESTION.md` records classical coverage-age calculations,
  known threshold-count alternatives, a cost budget and falsifiable next steps.
- No confirmation timings have been run at this checkpoint. Do not interpret the
  new controls' existence as a measured result.

Next: push/verify this checkpoint, build its release binary, execute exactly the
three-scenario confirmation matrix, preserve every repetition, then independently
review whether any coverage-specific performance advantage remains.

## Checkpoint 5 — confirmation rejects the candidate; next theory gate executed

- Executed the exact predeclared confirmation from
  `2c3ea0cba241b79029218a9138df04b04d465b12`: 363 retained rows, 33 groups,
  eleven balanced repetitions, CPU4, all exact outputs and final drains passed.
- Coverage loses all three selected observed-median comparisons. The low-
  occupancy exception is removed by OccupancyTree (12.099766 ms vs coverage
  14.336686 ms active), not by ActiveHeap alone (19.847339 ms).
- Independent numeric/provenance review reproduced every generated table value,
  checked source/binary hashes, traces and paired lifecycle arithmetic. It records
  material dispersion and does not claim stable hardware ranking or significance.
- `ROUND2.md` resolves H1-H4 and C1-C4. Correct read elimination survives, while
  substantive originality and a total-cost breakthrough do not. Baseline engine
  files remain byte-identical to the fixed baseline; no integration or main merge.
- Data checkpoint whitespace check recognizes the CSV writer's CRLF line
  terminators with Git's cr-at-eol option; retained CSV byte hashes stay intact.
- Corrected a prose-only round1 typo: BlockTree dense n=1,048,576 median is
  14.544900 ms (rounded 14.545), not 14.551. Raw CSVs and generated summary were
  already correct and are unchanged. Numeric audits covered generated tables.
- `COST_BUDGET.md` evaluates an explicitly optimistic cleanup-free scenario from
  paired retained runs. Hot and low-occupancy controls already spend almost no
  active time in cleanup, so that saving cannot fund broad extra bookkeeping.
- Continued #13 by separating mixed-trace required emissions (1,891,319) from
  Scan non-output inspections (65,217,545). Existing eager/lazy trees already
  reduce inspections but lose total time; read count alone is again insufficient.
- First theory step for #13: `HORIZON_LIMIT.md` formalizes count-only information
  loss as the horizon advances. It is an elementary specialization of the existing
  record-only counterexample, not a new general lower bound. Exact-minimum
  metadata is an explicit counterexample to overbroad space-only claims.

Next: continue #13 by separating required output cost from avoidable inspections
in a regime with a real cost budget, then compare known summaries and integer/
timer structures under an explicit metadata/update model. No further prototype
is justified merely by a new name or a zero reread count. Research remains open.
