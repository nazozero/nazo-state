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

1. Baseline audit and literature/model notes are saved; do not repeat discovery.
2. Rust 1.100.0 is available via `~/.cargo/bin/cargo +1.100.0`.
3. Finish implementing minimal deterministic research prototypes and an independent scan
   oracle. Keep prototype changes out of `src/`.
4. Test exact deadlines, renewals, deadline decreases, replacement, deletion,
   sparse expiry, hash concentration and group invalidation.
5. Commit and push before running longer experiments. Compare equal operations
   and semantics; record all compact per-trial aggregate results, including losses.
6. Obtain independent review and determine the supported stage conclusion.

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
