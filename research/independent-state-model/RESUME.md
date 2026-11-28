# Independent state-model research: resume here

- Tracking issue: <https://github.com/nazozero/nazo-state/issues/4>
- Branch: `research/independent-state-model-20261129`
- Fixed baseline: `306d40af3cbf2fa591ddc7735064078ce2000903`
- Toolchain: Rust **1.100.0** (actual available rustc: `0ef1bc386`, LLVM 23.1.5).
- Status: nine deadline components implemented, including a coverage-based
  candidate and its group-tree ablation. Basic invention claims rejected by
  published precedents; coverage specialization's originality is not established.
  Checkpoint 2 passes fmt, 10 model tests and all-target Clippy. Independent
  pre-measurement review is recorded. Ready for timed matrix; no timing claims yet.
- Research is **open**. A checkpoint or completed prototype does not conclude it.

## Isolation

Read only this branch, the fixed baseline, and published prior art. Do not inspect
other parallel research branches, PRs, issues, candidates, experiment outputs, or
workspace research directories. Supporting investigators belong to this track
and obey the same restriction. Shared, unmodified compiler/dependency caches are
infrastructure, not candidate evidence.

## Recovery procedure

1. Clone this branch, verify `git status`, and read the latest comment on issue #4.
2. Read `CHARTER.md`, `SEMANTICS.md`, `JOURNAL.md`, then the files linked by the
   latest journal entry. Distinguish planned runs from completed runs.
3. Use Rust 1.100.0. Record compiler, target, CPU visibility, affinity and run
   conditions. Do not silently substitute an older compiler.
4. Execute the next concrete action below. Before expensive work, commit and push
   a recovery checkpoint, including commands, inputs and expected outputs.
5. After each independently valuable step, commit/push and update issue #4.
6. No merge to main without independent review. Do not close the issue because
   a conversation ends or a local experiment finishes.

## Next concrete actions

1. Read `LIMITS.md`, `PRIOR_ART.md`, `DEADLINE_MODEL.md`, `COVERAGE_MODEL.md` and
   `deadline-lab/README.md`.
2. Verification is complete at checkpoint 2; inspect the exact source SHA and
   retain it with the matrix results.
3. After the runnable checkpoint is pushed, build release bench with Rust
   1.100.0 and run `python deadline-lab/scripts/run_matrix.py --output results/round1`
   from this research directory. The runner pins to one available CPU and writes
   compact per-run timing, deterministic work and environment records.
4. Test H1-H4 and C1-C4 using total maintenance costs and strong controls. If no distinct
   new contribution survives, record failure and derive the next independent
   problem rather than integrating a merely renamed known mechanism.

## Local initialization environment

The initial checkout is `/workspace/scratch/03279438d773/nazo-state`. The existing
compiler/cache is at `/workspace/scratch/f24e11454917/toolchain/`. Only compiler
and package-cache infrastructure is reused from that location. This is not a
portable dependency: another session may instead install `rustup toolchain
install 1.100.0 --profile minimal`.

Baseline command (completed: 43 regular tests and 2 doctests passed):

```sh
cargo +1.100.0 test --locked --all-features
```

Keep small raw per-run aggregates, seeds, exact commands, source checksums and
counterexamples. Do not commit build directories, binaries, large traces or
redundant synthetic datasets.
