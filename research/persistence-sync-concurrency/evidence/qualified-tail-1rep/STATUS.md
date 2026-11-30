# Registered v1 tail plan: not executed

This plan was preregistered but no measurement child directory was created.
The completed fixed-work v1 matrix subsequently showed a large interval between
the first and last baseline worker finishing: all 36 four-worker baseline
processes exceeded 10%, with median 34.773% and maximum 50.439%. A worker that
reaches its fixed amount of work leaves the workload, so the latter part of a
large per-worker batch cannot be called a constant four-caller population.

The original `tail-plan.json`, its controller/generator identities and all v1
measurement files remain unchanged. Exact source copies are in
`../harness-fixed-v1/manifest.json`. This is a documented change of the proposed
measurement method before any long-tail run, not removal or rerunning of an
unfavorable long-tail result.

A separate keep-callers v2 plan will use real additional requests after each
worker's minimum until all workers reach the common stop. It records the final
in-flight drain and actual per-role sample populations. Its builds, plan,
functional checks and eventual results have separate identities and directories.

See `../../REVIEW_RESULTS.md` and `../results-review-v2.json` for the original
fixed-work evidence and its independently reconstructed arithmetic.
