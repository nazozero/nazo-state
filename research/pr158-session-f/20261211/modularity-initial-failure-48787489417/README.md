# Initial modularity CI failure: portable function identity

[Run 48787489417](https://github.com/nazozero/nazo-state/actions/runs/48787489417),
job `149991533256`, executed harness
`35e16d595a797c7f4642e97ff6c3b0a405a4c1f4`. It failed in the static checks before
the first production build. The original 54,839-byte artifact is retained
unchanged as `original.zip`, SHA-256
`898207002b391e3143d8bc53902c43855f49ad14038a2d6b65da6bc913e63e25`.
`original-job.log.xz` losslessly preserves the original decoded GitHub job log,
including original trailing whitespace; its byte hashes are in `github-receipt.json`.

The exact failed check was
`test_measure_capacity_cleanup_ast_match_measured_health`: the runner's digest
of `ast.dump(measure)` was `31bc2c2928e5008609bbd8931feab4f128455282225b9738700022db71dabb13`,
while the preparation's Python 3.12 AST display digest was
`7c1c0412859265780fd4d660c60c7ab85148c93774c446d6b7cbca44c900abc4`.
The other 29 static checks passed. No Cargo production build, service or
performance cell ran.

## Diagnosis and correction

All 12 retained harness inputs match their original hash records. The retained
measurement file matches the published Git bytes, and each of its six inherited
functions is byte-identical to the original health function in `7411d47`.
Omitting optional empty AST fields reproduces the observed runner digest
exactly. The runner's precise Python version was not recorded; no particular
version is asserted here.

The minimal correction hashes the **exact original UTF-8 function source**
instead of the interpreter-dependent AST display. The six new source hashes
were independently computed from the unchanged health source, rather than
accepting a modified measurement function. Historical AST hashes remain in the
protocol record. This is a stricter textual identity check: changing a comment,
whitespace or executable body changes the hash.

Only the static identity check, its protocol/input hash records and explanatory
documentation change. Product source, driver, measurement functions, profile,
AA gate, thresholds, schedule and timing boundaries remain unchanged.
The revised static suite passes 30/30 locally with all real subprocess creation
forbidden by the suite. A fresh remote execution is still required; the
original job remains failed and contributes zero performance samples.

Read-only verification, using local Git objects for both pinned commits:

```bash
PYTHONDONTWRITEBYTECODE=1 python3 \
  research/pr158-session-f/20261211/modularity-initial-failure-48787489417/review_failure.py \
  --repo . --health-repo /path/to/checkout-containing-7411d47
```

`source-review.json` retains the detailed source comparison, including the
initial naive serialization attempt and the corrected optional-field rendering.
`revised-static-checks.json` and its stdout/stderr contain the actual post-fix
static result. Neither report is a production or performance result.
