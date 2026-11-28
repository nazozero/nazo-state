# Space–time state research: recovery checkpoint

Issue: <https://github.com/nazozero/nazo-state/issues/5>

Baseline commit: `306d40af3cbf2fa591ddc7735064078ce2000903`

Branch: `research/spacetime-model-20261129`

Research compiler: **Rust 1.100.0**, not floating `stable`.

## Current stage

2026-11-29, Asia/Shanghai. Stage 1 is in progress. This checkpoint freezes the
initial scope and candidate hypotheses before implementation and extended work.
No main-branch merge is authorized by this research record. Independent review
is required before any merge. No discovery or performance breakthrough is claimed.

Only the fixed baseline production code and external literature have been read.
Other parallel research tracks' candidate results and branches have not been read.
Internal reviewers investigate baseline semantics, primary literature and
independent mathematical counterexamples in parallel.

## Files to read to resume

1. `README.md`: stage gates and experimental contract.
2. `candidates.md`: frozen hypotheses and rejection criteria.
3. This file, then subsequent evidence files once present.

## Immediate next actions

1. Install/verify exactly Rust 1.100.0; preserve `rustc -Vv`, CPU, kernel,
   affinity/cgroup and memory provenance before measurements.
2. Finish baseline audit and primary-source comparison; preserve counterexamples.
3. Implement minimal deterministic research prototypes and an independent scan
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
