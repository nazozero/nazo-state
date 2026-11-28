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

## Completed measurements and next actions

Initial source checkpoint: `beb66218b8b0ede5d3619b82b5ab6bbf7d27964a`.
Draft PR: <https://github.com/nazozero/nazo-state/pull/10>.
Independent API follow-up: <https://github.com/nazozero/nazo-state/issues/11>.

- Initial component matrix: **490/490 trials**, five per case, completed without
  a validation failure. Results and exact provenance: `results/components/`.
- Shared lifetime domains: **40/40 trials**, five per case, completed without a
  validation failure. Results and exact provenance: `results/cohorts/`.
- All runs were serialized and pinned to CPU 0 of the available virtualized
  Xeon 8573C execution host. Component matrix wall time was about 121 seconds.
- The exact-source PR CI and Rust 1.100.0 research CI both passed:
  <https://github.com/nazozero/nazo-state/actions/runs/46170759408> and
  <https://github.com/nazozero/nazo-state/actions/runs/46170759404>.

**Stage conclusion is not frozen yet.** Initial data exposes a missing stronger
comparator: a single conservative global minimum over the flat certificates may
supply the tree's no-expiration shortcut without a tree. Do not report the large
no-due speedup as evidence that a hierarchy is necessary.

1. The strengthened run is complete at source
   `36367bb76f39c442255c6cd2c212ca1cd66927bc`: **520/520** expiry trials and
   **50/50** lifetime-domain trials passed all outcome checks. Data and provenance
   are in `results/strengthened/` and `results/strengthened-cohorts/`.
2. Across both rounds there are **1,100 compact measured trials**. Preserve both
   rounds. Initial results are diagnostic; final comparisons use the stronger
   baselines within the second round. Cross-round timings are not controlled
   evidence of a tie-break optimization gain: other baselines changed too.
3. Independent review of the strengthened expiry data is complete and saved in
   `final-results-review.md`; arithmetic and matched outcomes pass. Mathematical
   review is saved in `factorization-review.md`, with all stated qualifications
   incorporated in `factorization.md`.
4. The final 50 minimal-cohort trials are complete at source
   `7ae9493afe1af0db9b8464ea41007cb502fcfdd2`; data and provenance are in
   `results/minimal-cohorts/`. All outcome checks passed. Total measured trials:
   **1,150**, retained compact result files about 250 KB.
5. Final report interpretation uses strengthened expiry data (source `36367bb`)
   and minimal-cohorts data (source `7ae9493`). Older rounds remain diagnostic
   records; no cross-round speed ratio is a controlled causal comparison.
6. Independent final-cohort review and final report text are being completed.
   No more performance work is planned unless review identifies a concrete risk.
7. Finalize recovery actions and PR #10; #11 tracks metadata-only renewal and #12
   safe concurrent certificate repair. Keep broader #5 open and do not merge main.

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
