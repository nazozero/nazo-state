# Space–time state research: recovery checkpoint

Issue: <https://github.com/nazozero/nazo-state/issues/5>

Baseline commit: `306d40af3cbf2fa591ddc7735064078ce2000903`

Branch: `research/spacetime-model-20261129`

Research compiler: **Rust 1.100.0**, not floating `stable`.

## Current stage

2026-11-29, Asia/Shanghai. Stage 1 is in progress. Initial candidates are frozen; the primary-source audit, baseline audit and
independent model/refutation notes are now complete. Bounded witnesses execute
successfully. Rust 1.100.0 was installed and verified on the execution host.
No main-branch merge is authorized by this research record. Independent review
is required before any merge. No discovery or performance breakthrough is claimed.

Only the fixed baseline production code and external literature have been read.
Other parallel research tracks' candidate results and branches have not been read.
Internal reviewers investigate baseline semantics, primary literature and
independent mathematical counterexamples in parallel.

## Files to read to resume

1. `README.md`: stage gates and experimental contract.
2. `candidates.md`: frozen hypotheses and rejection criteria.
3. `model.md`, `model_checks.py`, `results/model-checks.json`: proofs and witnesses.
4. `prior-art.md`: primary sources and originality boundaries.
5. `baseline-audit.md`: source-level contract and costs.
6. `results/environment.json`: actual compiler and host provenance.
7. This file for the next actions.

## Immediate next actions

1. Component B is implemented and independently reviewed: `prototype/README.md`,
   `prototype/src/lib.rs`, `prototype/src/bin/bench.rs`, and
   `prototype/tests/differential.rs`.
2. Rust 1.100.0 baseline all-feature tests passed (45 passed, 3 ignored subprocess
   entrypoints). Component tests pass: 14 unit tests and 4 independent differential
   tests, including 112,344 bounded histories and 36,864 random steps. All 120
   smoke cases passed. `review.md` records independent checks and scope corrections.
3. Candidate C is implemented with matched contiguous static groups, exact TTL,
   no resurrection and checked generation overflow. Its 7 unit tests and final
   four-case smoke passed. Both candidates passed release tests and all-target
   Clippy. No performance results are claimed until the frozen measured runs.
4. Before timing, finish/freeze all source changes and stop other CPU-heavy work.
   Execute `python3 research/spacetime/run.py --trials 5 --out
   research/spacetime/results/components` from the repository root. The runner
   records exact provenance and refuses uncommitted timing sources.
5. Run `python3 research/spacetime/summarize.py research/spacetime/results/components`.
   Also run `python3 research/spacetime/run_cohorts.py --trials 5 --out
   research/spacetime/results/cohorts` sequentially, not concurrently.
   Inspect all wins and losses, capacities, renewal cleanup debt and concentrated
   hashes. Preserve compact per-trial aggregates and publish the result checkpoint.
6. Review results independently; write the supported stage conclusion and create
   linked issues for independent open questions. Keep the research issue open
   while the broader objective remains unresolved. No merge to main.

## Recovery commands

```sh
git clone --single-branch --branch research/spacetime-model-20261129 https://github.com/nazozero/nazo-state.git
cd nazo-state
git status --short
git log -5 --oneline
cat research/spacetime/STATUS.md
```

Do not replace the fixed baseline when main advances. Do not read another
research track before completing and preserving this track's first-round result.
Retain deterministic generators, seeds, exact commands and compact measurements;
do not commit raw traces, build artifacts or large generated datasets.
