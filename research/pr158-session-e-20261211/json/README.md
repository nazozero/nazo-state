# Session E: JSON read selection without full pointer strings

## Baseline and scope

This independent candidate starts at PR #158 commit
`3207c15d75d926846fde6d3e368d4de81a4dca3d`. The fetched main reference is
`6b95449d493b72690265a5ec23ec0c7dcad1bf8e`.
Branch: `research/pr158-session-e-json-selection-20261211`.
Only `src/native/json.rs` and its new `selection_tests.rs` are copied from the
session E combination tree. Search and Vector changes are absent.

## Algorithm

A common generic evaluator carries either full JSON pointer strings for
mutation targets or encoded pointer lengths for read selection. Read matches,
JSON path rendering, and Search JSON projection use the length representation,
avoiding construction and copying of complete pointer strings at each step.
Traversal order, selected node identity, typed values, and cumulative resource
accounting remain in the same evaluator. Parsing and the upstream JSONPath
library's located selections retain their existing behavior.

## Counterexamples and invariants

The tests keep an independent copy of the baseline location-building evaluator.
Pointer accounting must count UTF-8 bytes, JSON pointer escaping of slash and
tilde, separators, empty field names, and decimal index widths. Counting Unicode
characters, final output bytes alone, or only matched terminal paths changes the
existing budget boundary. Recursive filters also charge traversed intermediate
locations. Tests compare duplicate selections, wildcard/recursive traversal,
filter order, legacy/modern rendering, typed FP16/FP32 values, computed-path
errors, and both sides of the cumulative path-budget boundary. Mutation target
pointers must remain byte-for-byte equal to the baseline.

## Validation status

The parent session reports **74/74 selected checks in the combination tree**.
That report is context only: it does not establish standalone correctness,
independent performance, or an integration-ready benefit for this branch.
This worktree has not been compiled, tested, or benchmarked independently.
Acceptance requires independent functional and feature-build checks plus
controlled path-selection, native JSON, TCP and combined Search projection
experiments, with equivalent outputs/errors and CPU, memory and latency
measurements. No measured gain is claimed here.

`tools/source_manifest.py freeze` and `check` record the exact source tree;
they are provenance checks, not runtime validation.
