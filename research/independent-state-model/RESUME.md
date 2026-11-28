# Independent state-model research: resume here

- Parent issue: <https://github.com/nazozero/nazo-state/issues/4>
- Follow-up question: <https://github.com/nazozero/nazo-state/issues/13>
- Branch: `research/independent-state-model-20261129`
- Fixed baseline: `306d40af3cbf2fa591ddc7735064078ce2000903`
- Toolchain: Rust **1.100.0** (rustc `0ef1bc386`, LLVM 23.1.5).
- Status: **no substantial originality or whole-engine breakthrough established**.
  Coverage candidate rejected on present evidence after stronger controls.
  Two rounds contain 3,036 timed aggregate rows; all correctness checks passed.
  Main and baseline engine code are unchanged. No PR/merge has been made.
- Research is **open**. Completion of this candidate's falsification does not
  conclude the overall research objective.

## Isolation

Read only this branch, the fixed baseline, and published prior art. Do not inspect
other parallel research branches, PRs, issues, candidates, experiment outputs, or
workspace research directories. Supporting investigators belong to this track
and obey the same restriction. Shared, unmodified compiler/dependency caches are
infrastructure, not candidate evidence.

## What has actually been established

1. Baseline semantics and scoped elementary constraints: `SEMANTICS.md`,
   `LIMITS.md`. Baseline tests: 43 ordinary tests and 2 doctests pass.
2. Published-prior-art gate: `PRIOR_ART.md`. Several independently derived ideas
   are already known; do not relabel them as inventions.
3. Candidate proofs, adversaries and preregistered hypotheses:
   `DEADLINE_MODEL.md`, `COVERAGE_MODEL.md`.
4. First matrix: `ROUND1.md`, `results/round1/`, executed source
   `a3263478b8bbd093a6e593ce64d702f080c7c446`. Nine variants, eleven scenarios,
   three sizes, nine repetitions: 2,673 rows. Coverage loses 32/33 observed-median
   cases. One low-occupancy exception was tested further, not selected as success.
5. Targeted confirmation: `CONFIRMATION_PLAN.md`, `ROUND2.md`, `ROUND2_REVIEW.md`,
   `results/round2/`, executed source
   `2c3ea0cba241b79029218a9138df04b04d465b12`. Eleven variants, three fixed cases,
   n=1,048,576, eleven repetitions: 363 rows. Coverage loses all three cases to
   a control. OccupancyTree, not ActiveHeap alone, removes the earlier exception.
6. Twelve reference-model tests pass across all eleven variants; fmt, Clippy with
   denied warnings and independent cross-review completed. These validate the
   serialized fixed-slot deadline model, not concurrency or a full state engine.
7. Next-question analysis has started: `NEXT_QUESTION.md`, `COST_BUDGET.md`,
   `HORIZON_LIMIT.md`. An old-horizon count alone cannot certify arbitrary new
   horizons without a worst-case scan; this is a scoped elementary consequence,
   not a universal space/time lower bound. One exact minimum disproves the latter.

## Next concrete research actions

1. Read `ROUND2.md` and the review before proposing to integrate the candidate.
   Do not rerun either full matrix merely to search for favorable timings.
2. Continue issue #13's operation/space model: exact deadlines, monotone horizons,
   arbitrary assignments, W stable slots and S auxiliary words; explicitly charge
   access to old deadlines and all output work.
3. Use `COST_BUDGET.md` to reject all-update bookkeeping in near-zero-maintenance
   regimes. The existing mixed trace has a larger cleanup share, but it includes
   required expiration/output work. Its 1,891,319 emissions and 65,217,545
   Scan non-output inspections are separated in the cost note; familiar trees
   already reduce those reads while losing total time. Derive which residual
   inspections can be avoided without larger replacement costs before another
   implementation; do not call the all-free scenario an achievable speedup.
4. Compare existing horizon counts, cached extrema/second extrema, tournament
   summaries, tickless wheels and integer-key structures within the same model.
   Determine what evidence becomes stale when the horizon advances and what each
   update must maintain. Do not hide an ordered index in uncounted record fields.
5. Seek a distinguishable update/probe tradeoff for unresolved low-deadline
   subsets. Try cold-safe-slot, repeated-minimum, horizon-jump and shortening
   adversaries first. If the result reproduces known structure or cannot repay
   its cost, record rejection and select a different cost center from the contract.
6. Only then implement the smallest justified candidate. Before expensive work,
   push a checkpoint with exact commands, seeds and expected outputs; independently
   review the result. No main merge without independent review.

## Reproduction and retention

`deadline-lab/README.md` documents the executable. Each round's environment JSON
records exact source, Rust-source hashes, binary hash, commands and logical CPU
selection. Replay its exact source commit; later enum additions can affect code
generation. There is no claim of physical-core exclusivity or production tails.

Round1 retained nine variants; round2 is a targeted eleven-variant confirmation,
not a repeated full matrix. Keep the two datasets separate. Preserve all per-run
aggregates and count setup, active work and eventual drainage as documented.
Do not commit binaries, target directories, giant traces or redundant datasets.

The original checkout is `/workspace/scratch/03279438d773/nazo-state`. The shared
compiler/cache is `/workspace/scratch/f24e11454917/toolchain/`; only compiler and
package-cache infrastructure is used there. Another session can install
`rustup toolchain install 1.100.0 --profile minimal` instead.

GitHub checkpoints use authenticated Git-data APIs because this checkout's
ordinary HTTPS push has no credentials. Verify the remote ref and byte-identical
Git tree before reporting a push, then fetch/reconcile only this named branch.
Never move or overwrite another research branch.
