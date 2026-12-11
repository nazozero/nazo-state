# Session E: bounded Search vector result selection

## Baseline and scope

This independent candidate starts at PR #158 commit
`3207c15d75d926846fde6d3e368d4de81a4dca3d`. The fetched main reference is
`6b95449d493b72690265a5ec23ec0c7dcad1bf8e`.
Branch: `research/pr158-session-e-knn-prefix-20261211`.
Only `src/native/search.rs` and its new `vector_selection_tests.rs` are
copied from the session E combination tree. JSON and Vector changes are absent.

## Algorithm

The FLAT scan retains borrowed document/key references with each document's
minimum vector distance. This removes an owned key copy and a subsequent map
lookup per candidate. The final candidate stage partitions the requested K
prefix and sorts that prefix using the unchanged complete comparator:
distance `total_cmp`, document sequence, physical key. For N candidates this
changes ordering work from O(N log N) to O(N + K log K) when K is bounded.
Distance evaluation and the graph candidate-generation algorithm are unchanged.
Graph candidates also pass through the same bounded final ordering stage.

## Counterexamples and invariants

The tests retain a separate full-sort baseline, including graph candidate
growth before filtering. They cover K=0, K at/above population, filters, ranges,
JSON document minima, equal distances, update/delete/reinsert, and key ties.
NaN payload/sign, infinities, signed zero, floating-point distance bits, invalid
blob validation, and expired deadlines cannot be replaced by ordinary partial
floating-point comparisons or an early K=0 return. Selecting points before
deduplicating JSON documents is not equivalent to selecting document minima.

## Validation status

The parent session reports **74/74 selected checks in the combination tree**.
That report is context only: it does not establish standalone correctness,
independent performance, or an integration-ready benefit for this branch.
This worktree has not been compiled, tested, or benchmarked independently.
Before acceptance it needs its own functional and feature-build checks plus
controlled native, TCP, and cross-node comparisons with the frozen baseline,
including throughput, P99, CPU and memory. No measured gain is claimed here.

`tools/source_manifest.py freeze` and `check` record the exact source tree;
they are provenance checks, not runtime validation.
